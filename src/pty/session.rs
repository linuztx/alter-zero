//! What an interactive session's threads share (`docs/tools/interactive-shell.md`):
//! the two views of its output, when output last arrived, whether it has
//! exited — and the handshake that decides **who reports the exit**.
//!
//! Three parties touch a session. Its **monitor** (a thread in
//! [`crate::background`]) feeds every chunk of output in and records the
//! exit; it looks less often while no call waits, so a call that begins to
//! wait knocks it awake (`docs/performance/idle-cpu.md`). A **waiting call** — `bash` with `tty`, or `bash_session` — blocks
//! until the session settles ([`super::settle`]) and then takes a **look**:
//! the model-facing report of what happened since the previous one. And the
//! **event loop** hears of the session through the registry's events.
//!
//! The exit is the delicate part. When the model *saw* the exit — a call's
//! report said `Exit code: N` — a `[background] … completed` notice after it
//! would be noise at best and an automatic follow-up turn at worst. So the
//! party that finishes last **finalizes**: a monitor that finishes with no
//! call waiting finalizes at once, unobserved ([`Finish::Now`]); one that
//! finishes while a call waits leaves it to that call ([`Finish::Waiter`]),
//! which finalizes on its way out ([`SessionIo::end_wait`]) — observed
//! exactly when the report it composed covered the exit.
//!
//! No process here: the tests drive it from threads standing in for the
//! monitor, the way the agent loop is tested with fake rounds.

use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::fold::{Fold, HeadTail};
use super::pace::Pace;
use super::probe::Probe;
use super::question;
use super::report::{self, Status, View, Waiting};
use super::screen::Screen;
use super::settle::{self, Observation, Settle, WaitKind};
use super::spawn::LineMode;
use super::transcript::Transcript;

/// How often a waiting call wakes, with nothing new, to re-ask its cancel and
/// hand-off predicates — short enough that Esc and Ctrl+B act at once.
const WAIT_POLL: Duration = Duration::from_millis(20);

/// The longest a **burst** of output lasts ([`Transcript::new_burst`]): the
/// writes a program makes for one frame (an erase, a move, the text) land
/// inside it, and a program redrawing a line — however fast it animates —
/// changes it again in a later one.
const BURST_SPAN: Duration = Duration::from_millis(100);

/// How often a waiting call streams the session to its running cell, at
/// most — a redrawn progress bar reaches the screen at a steady pace instead
/// of once per write, each update sampled between two of its frames
/// ([`super::pace`], `docs/tools/interactive-shell.md`).
const STREAM_INTERVAL: Duration = Duration::from_millis(50);

/// How long a terminal a call waits on must be quiet — no output, no input —
/// before the monitor probes what its program is blocked in
/// ([`SessionIo::probe_interval`]): soon enough for the answer to be in by
/// [`settle::PROMPT_QUIET`], late enough that a program mid-answer is not
/// caught between its reads.
pub const PROBE_QUIET: Duration = Duration::from_millis(200);

/// How often the monitor probes a terminal a call waits on, at most — a
/// handful of `/proc` reads each time ([`SessionIo::probe_interval`]).
pub const PROBE_INTERVAL: Duration = Duration::from_millis(200);

/// The longest the monitor leaves a session nobody waits on between two
/// probes ([`SessionIo::probe_interval`]): how late, at worst, a question
/// asked without a word is noticed.
pub const UNWATCHED_PROBE_MAX: Duration = Duration::from_secs(10);

/// The most line feeds fed to the transcript before the lines it finished
/// are taken for the stream ([`SessionIo::absorb`]) — well inside its
/// retention cap, which a line feed applies.
const STREAM_SLICE_LINES: usize = super::transcript::MAX_RETAINED_LINES / 2;

/// `bytes` cut after every `lines`-th line feed (a newline, a vertical tab
/// or a form feed — each moves a terminal's cursor down a row), the last
/// piece holding whatever follows. The transcript's parser carries a
/// sequence split between two pieces over.
fn line_slices(bytes: &[u8], lines: usize) -> impl Iterator<Item = &[u8]> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let cut = rest
            .iter()
            .enumerate()
            .filter(|(_, byte)| matches!(byte, b'\n' | 0x0b | 0x0c))
            .nth(lines.max(1) - 1)
            .map_or(rest.len(), |(at, _)| at + 1);
        let (piece, tail) = rest.split_at(cut);
        rest = tail;
        Some(piece)
    })
}

/// The most settled text one waiting call streams to its running cell; past
/// it only the live rows keep moving. The cell is replaced by the report
/// when the call ends, and the report keeps its own tail.
const STREAM_MAX_BYTES: usize = 64 * 1024;

/// See the module docs.
pub struct SessionIo {
    state: Mutex<IoState>,
    changed: Condvar,
    /// What wakes the session's monitor out of its idle poll
    /// ([`SessionIo::wake_monitor`]), once the monitor has said how.
    monitor_wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for SessionIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionIo").finish_non_exhaustive()
    }
}

struct IoState {
    /// When the session was created — the origin a launch waits from.
    created: Instant,
    transcript: Transcript,
    /// The screen — a TTY session's alone; a pipe has no screen to show.
    screen: Option<Screen>,
    /// Output chunks absorbed so far — what a [`Mark`] compares against.
    seq: u64,
    last_output: Option<Instant>,
    /// The monitor reaped the process and drained its output.
    finished: bool,
    code: Option<i32>,
    /// Calls blocked in [`SessionIo::wait`] (and not yet through `end_wait`).
    waiters: usize,
    /// A report composed since the exit said so.
    exit_reported: bool,
    /// The exit has been finalized (by the monitor or a waiter).
    finalized: bool,
    /// The event loop has been told about the session.
    announced: bool,
    /// The program reads its terminal key by key (raw mode) — a menu, an
    /// editor, a readline prompt — so it waits on keys wherever its cursor
    /// sits ([`IoState::awaiting_keys`]).
    reading_keys: bool,
    /// Where the line being typed began, while no Enter has submitted it
    /// ([`IoState::hold_typed_line`]).
    open_line: Option<(usize, usize)>,
    /// The nonempty primary prompt where a Node REPL line began. A fresh
    /// occurrence, or its continuation/editor prompt, answers the line.
    repl_prompt: Option<String>,
    /// The terminal reads whole lines (canonical mode) — `None` until the
    /// monitor has read its mode ([`SessionIo::set_line_mode`]). No single
    /// key reaches a program in line mode, so a screen it draws is a display
    /// rather than one it takes keys on ([`IoState::drawing_screen`]).
    canonical: Option<bool>,
    /// When the current burst of output began ([`BURST_SPAN`]) — `None`
    /// before any, and after input, whose answer starts a burst of its own.
    burst_began: Option<Instant>,
    /// What the monitor's probe last saw the program blocked in
    /// ([`super::probe`]) — [`Probe::Unknown`] again the moment output or
    /// input moves the session on.
    probe: Probe,
    /// When input was last written — quiet counts from it too, for the probe.
    last_input: Option<Instant>,
    /// Changes whenever output or input moves the session on. A probe may
    /// finish after that movement; its old verdict must then be discarded.
    probe_epoch: u64,
    /// Calls whose keys are still going in: a moment apart (`pty::keys`), and
    /// no faster than the program makes room for them. Until the writer says
    /// that they are out ([`SessionIo::typed`]) nothing on the screen answers
    /// them all, and no call looks.
    typing_calls: usize,
    /// When the last of the keys typed so far went in, which is where a
    /// waiting call counts the program's quiet from.
    typed_at: Option<Instant>,
    /// The last look showed the screen, not lines — what a program drawing
    /// on the main screen keeps showing while it edits in place
    /// ([`IoState::screen_view_now`]).
    screen_view: bool,
    /// The program switched to the alternate screen and has drawn nothing on
    /// it yet ([`Screen::undrawn`]).
    awaiting_frame: bool,
    /// When the alternate screen last switched to was first drawn on: a
    /// screen that never stops drawing is watched from its first frame as
    /// from a key ([`IoState::screen_answer_began`]).
    drawn_at: Option<Instant>,
    /// The terminal reads a whole line with echo off — a password prompt
    /// (`pty::spawn::LineMode::hides_input`, read by the monitor).
    hidden_input: bool,
    /// [`IoState::seq`] when input was last written: output past it is the
    /// program's answer ([`IoState::password_prompt`]).
    input_seq: u64,
    /// [`IoState::seq`] at the model's last look ([`SessionIo::look`]):
    /// output past it is news to the model ([`IoState::printed_since`]).
    looked_seq: u64,
    /// The last input submitted a line at a password prompt: until the
    /// program prints visible text ([`Transcript::answered`]) it is checking
    /// the password, and its silence ends no call.
    awaiting_answer: bool,
    /// The output folded a second time as **data** — tabs and trailing
    /// spaces kept, both ends kept past the cap (`docs/tools/bash-tools.md`) —
    /// for the report of a command that exits inside its own launch. A TTY
    /// session's alone: a pipe's transcript already is its data.
    data: Option<DataView>,
    /// The file the session's whole output is teed to, which a report that
    /// cut it names ([`HeadTail::render`]).
    log: Option<std::path::PathBuf>,
    /// The model has looked at the session — the data view is for a
    /// launch's one report of everything, never a report of what is new.
    looked: bool,
    /// The program switched to the alternate screen at some point: what it
    /// drew there is a screen, never lines of data.
    alternate_used: bool,
    /// The command exited leaving a process of its own running (`server &
    /// …`), which stopped with it — what the report tells the model how to
    /// avoid (`llm::tools::REAPED_NOTE`).
    stranded: bool,
    /// The model has been told that this session waits for input
    /// ([`SessionIo::take_unseen_prompt`]) and has not looked at it since: it
    /// is not told again.
    prompt_told: bool,
    /// The model's last look said the session waits for input, and nothing
    /// has been typed into it since: that it does is no news.
    waiting_known: bool,
}

/// The output as data: the fold a plain command's pipe always had, and what
/// of it is kept for the model.
#[derive(Default)]
struct DataView {
    fold: Fold,
    kept: HeadTail,
}

/// A point in a session's output history — taken before a call writes its
/// input (or at launch) so the output that answers it is counted from there,
/// even the echo that arrives before the call starts waiting.
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    at: Instant,
    seq: u64,
}

/// Why a waiting call stopped waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitEnd {
    /// The session settled.
    Settled(Settle),
    /// The call's own cancel fired (Esc).
    Cancelled,
    /// The hand-off predicate fired (Ctrl+B on the running command).
    Handoff,
}

/// Who finalizes an exit the monitor has just recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    /// Nobody is waiting: the monitor finalizes it now, unobserved.
    Now,
    /// A call is waiting; it finalizes on its way out.
    Waiter,
}

impl SessionIo {
    /// A session's shared state — with a screen for a TTY session.
    #[must_use]
    pub fn new(tty: bool) -> Self {
        Self::with_waiters(tty, 0)
    }

    /// [`new`](Self::new), with the launching call already registered as a
    /// waiter — so a command that exits before the call gets to wait still
    /// leaves its exit for that call to report.
    #[must_use]
    pub fn waited(tty: bool) -> Self {
        Self::with_waiters(tty, 1)
    }

    fn with_waiters(tty: bool, waiters: usize) -> Self {
        Self {
            state: Mutex::new(IoState {
                created: Instant::now(),
                transcript: if tty {
                    Transcript::new()
                } else {
                    Transcript::for_pipe()
                },
                screen: tty.then(Screen::default),
                seq: 0,
                last_output: None,
                finished: false,
                code: None,
                waiters,
                exit_reported: false,
                finalized: false,
                announced: false,
                reading_keys: false,
                open_line: None,
                repl_prompt: None,
                canonical: None,
                burst_began: None,
                probe: Probe::Unknown,
                last_input: None,
                probe_epoch: 0,
                typed_at: None,
                typing_calls: 0,
                screen_view: false,
                awaiting_frame: false,
                drawn_at: None,
                hidden_input: false,
                input_seq: 0,
                looked_seq: 0,
                awaiting_answer: false,
                data: tty.then(DataView::default),
                log: None,
                looked: false,
                alternate_used: false,
                stranded: false,
                prompt_told: false,
                waiting_known: false,
            }),
            changed: Condvar::new(),
            monitor_wake: OnceLock::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, IoState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does the session have a terminal (and so a screen, and input)?
    #[must_use]
    pub fn is_tty(&self) -> bool {
        self.lock().screen.is_some()
    }

    /// Now, in the session's output history (see [`Mark`]).
    #[must_use]
    pub fn mark(&self) -> Mark {
        Mark {
            at: Instant::now(),
            seq: self.lock().seq,
        }
    }

    /// Register a call as a waiter — **before** it acts on the session — and
    /// return the [`Mark`] its wait counts from. Every `begin_wait` must be
    /// followed by [`end_wait`](Self::end_wait). Wakes the monitor, whose
    /// idle poll may have backed off: the call's probe, line mode and exit
    /// want it brisk from now on ([`unwatched_quiet`](Self::unwatched_quiet)).
    pub fn begin_wait(&self) -> Mark {
        let mark = {
            let mut state = self.lock();
            state.waiters += 1;
            Mark {
                at: Instant::now(),
                seq: state.seq,
            }
        };
        self.wake_monitor();
        mark
    }

    /// How long the session has been quiet — no output, no input — with no
    /// call waiting on it; `None` while one waits. What its monitor's idle
    /// poll backs off by (`docs/performance/idle-cpu.md`): a session left to
    /// itself is looked in on less and less often, one a call waits on as
    /// often as the call needs.
    #[must_use]
    pub fn unwatched_quiet(&self) -> Option<Duration> {
        let state = self.lock();
        (state.waiters == 0).then(|| state.last_activity().elapsed())
    }

    /// Make a session quiet for `quiet` already, as if its last output, and
    /// what was last typed into it, came that long ago: the tests' seam for a
    /// quiet they need not wait out ([`unwatched_quiet`](Self::unwatched_quiet)).
    #[cfg(test)]
    pub(crate) fn quiet_for(&self, quiet: Duration) {
        let mut state = self.lock();
        let then = Instant::now() - quiet;
        state.last_output = Some(then);
        state.last_input = state.last_input.map(|_| then);
    }

    /// Say how to wake the session's monitor ([`wake_monitor`](Self::wake_monitor)).
    /// Set once, as the monitor starts; a second call changes nothing.
    pub fn set_monitor_wake(&self, wake: Box<dyn Fn() + Send + Sync>) {
        let _ = self.monitor_wake.set(wake);
    }

    /// Wake the session's monitor out of its idle poll to look at the session
    /// now: a call has begun to wait on it, or it was told to stop. Nothing
    /// to do for a session whose monitor said no way to wake it.
    pub fn wake_monitor(&self) {
        if let Some(wake) = self.monitor_wake.get() {
            wake();
        }
    }

    /// The session's very beginning, in its output history — what a launch
    /// waits from, so output that arrived before the launching call began to
    /// wait still answers it.
    #[must_use]
    pub fn origin_mark(&self) -> Mark {
        Mark {
            at: self.lock().created,
            seq: 0,
        }
    }

    /// The monitor: fold a chunk of output into both views. Returns the query
    /// replies the terminal owes the program, and the lines the output
    /// finished (for the interim-output file).
    pub fn absorb(&self, bytes: &[u8]) -> (Vec<u8>, String) {
        let mut state = self.lock();
        let was_alternate = state.screen.as_ref().is_some_and(Screen::alternate);
        let replies = state
            .screen
            .as_mut()
            .map(|screen| screen.feed(bytes))
            .unwrap_or_default();
        let now = Instant::now();
        // A screen switched to: its first frame is watched for.
        if let Some(alternate) = state.screen.as_ref().map(Screen::alternate) {
            state.alternate_used |= alternate || was_alternate;
            if alternate && !was_alternate {
                state.awaiting_frame = true;
            }
            if state.awaiting_frame
                && (!alternate || !state.screen.as_ref().is_some_and(Screen::undrawn))
            {
                state.awaiting_frame = false;
                if alternate {
                    state.drawn_at = Some(now);
                }
            }
        }
        if state
            .burst_began
            .is_none_or(|began| now.saturating_duration_since(began) >= BURST_SPAN)
        {
            state.transcript.new_burst();
            state.burst_began = Some(now);
        }
        // A slice at a time: a line feed trims the transcript to its
        // retention cap, so a chunk with more lines than that would drop
        // lines the stream — the session's log — had not taken yet.
        let mut committed = String::new();
        for slice in line_slices(bytes, STREAM_SLICE_LINES) {
            state.transcript.feed(slice);
            committed.push_str(&state.transcript.take_committed());
        }
        state.answer_repl_line();
        if let Some(data) = state.data.as_mut() {
            data.fold.feed(bytes);
            let lines = data.fold.take_settled();
            data.kept.push(&lines);
        }
        state.seq += 1;
        state.probe_epoch += 1;
        state.last_output = Some(Instant::now());
        // Whatever the probe saw, the program has moved on since.
        state.probe = Probe::Unknown;
        drop(state);
        self.changed.notify_all();
        (replies, committed)
    }

    /// The monitor: nothing more comes. Returns the transcript's unfinished
    /// tail, for the interim-output file — a second time, nothing.
    pub fn end_output(&self) -> String {
        self.lock().end_output()
    }

    /// The monitor: the process exited (`code`, `None` for a signal) and its
    /// output is drained. Returns who finalizes the exit. Called under the
    /// registry's lock, as [`begin_wait`](Self::begin_wait) is for a call:
    /// one that names the session as it ends either waits on it here, or
    /// finds it gone (`BackgroundRegistry::join`).
    pub fn finish(&self, code: Option<i32>) -> Finish {
        let mut state = self.lock();
        let _ = state.end_output();
        state.finished = true;
        state.code = code;
        let finish = if state.waiters == 0 {
            state.finalized = true;
            Finish::Now
        } else {
            Finish::Waiter
        };
        drop(state);
        self.changed.notify_all();
        finish
    }

    /// The exit code once the process has finished — `Some(None)` for a
    /// signal, `None` while it runs.
    #[must_use]
    pub fn exit(&self) -> Option<Option<i32>> {
        let state = self.lock();
        state.finished.then_some(state.code)
    }

    /// The file the session's whole output is teed to — what a report that
    /// had to cut the output names, so the model can read the rest.
    pub fn set_log(&self, path: std::path::PathBuf) {
        self.lock().log = Some(path);
    }

    /// The monitor: the command exited leaving a process of its own running,
    /// which stops with it (see [`stranded`](Self::stranded)).
    pub fn set_stranded(&self) {
        self.lock().stranded = true;
    }

    /// Did the command exit leaving a process of its own running — a
    /// `server &` it started — which stopped with it?
    #[must_use]
    pub fn stranded(&self) -> bool {
        self.lock().stranded
    }

    /// The monitor: has this session — announced, running, nobody waiting on
    /// it — stopped to ask for input without the model knowing, quiet for
    /// `min_quiet`? `true` once: a dev server asking `Use another port?
    /// (Y/n)` in the background would otherwise wait unseen until someone
    /// looked, and a session told of is not told again until the model has
    /// looked at it, so a program that keeps asking cannot start turn after
    /// turn nobody reads (`docs/tools/bash-tools.md`). What counts is what
    /// looks like a question (`IoState::unseen_prompt_shape`), unless the
    /// probe sees a program at work behind it — or a read the probe sees,
    /// whatever the screen shows (`IoState::unseen_read`).
    pub fn take_unseen_prompt(&self, min_quiet: std::time::Duration) -> bool {
        let mut state = self.lock();
        let asks = state.unseen_read()
            || (state.unseen_prompt_shape()
                && (state.password_prompt() || state.awaiting_keys() || state.asks_in_words()));
        if !asks || state.quiet() < min_quiet {
            return false;
        }
        state.prompt_told = true;
        true
    }

    /// Has the model looked at the session since its last unseen prompt was
    /// told of ([`take_unseen_prompt`](Self::take_unseen_prompt))? What the
    /// event loop asks before it posts that prompt's `… is waiting for input`
    /// note: a companion call's look that came first already showed the model
    /// the prompt, and the note would only reach it after the answer
    /// (`docs/tools/bash-tools.md`).
    #[must_use]
    pub fn prompt_seen(&self) -> bool {
        !self.lock().prompt_told
    }

    /// Mark the session announced to the event loop; `true` when this call
    /// is the one that did (so it sends the event), `false` if it already was.
    pub fn announce(&self) -> bool {
        !std::mem::replace(&mut self.lock().announced, true)
    }

    /// Has the event loop been told about the session?
    #[must_use]
    pub fn announced(&self) -> bool {
        self.lock().announced
    }

    /// The screen as text, for the ↓ manager — `None` for a pipe session.
    #[must_use]
    pub fn screen_text(&self) -> Option<String> {
        self.lock()
            .screen
            .as_ref()
            .map(|screen| screen.snapshot().rows.join("\n"))
    }

    /// Is the session sitting at a prompt **now** — its screen awaiting keys
    /// and quiet for as long as a call of `kind` that began at `since` needs
    /// ([`settle::prompt_quiet`]), or a full-screen program that has drawn on
    /// for [`settle::SCREEN_BUSY`] since the call's keys — the test a wait
    /// settles on? What a report
    /// says even when the wait that preceded it timed out: a poll that saw
    /// nothing new ends on its timeout, but the program is no less at its
    /// prompt for that. Never for a pipe, or once it has exited.
    #[must_use]
    pub fn waiting(&self, kind: WaitKind, since: Mark) -> bool {
        let state = self.lock();
        // A timed-out input call can leave paced keys in flight. Count quiet
        // from their delivery too, as wait does, so its report and bashlist
        // do not turn the prompt those keys answer into a fresh question.
        let quiet = state.quiet();
        // The probe's read and the terminal's hidden line are exact: no
        // longer quiet than any prompt.
        let exact = state.probe == Probe::Reading || state.password_prompt();
        let needed = if exact {
            settle::PROMPT_QUIET
        } else {
            settle::prompt_quiet(kind, state.printed_since(kind, since))
        };
        // A full-screen program that never stops drawing takes keys all the
        // while (`settle::SCREEN_BUSY`).
        let drawing = state.drawing_screen()
            && state.printed_since(kind, since)
            && state.screen_answer_began(since).elapsed() >= settle::SCREEN_BUSY;
        // Words alone need a line's quiet (`settle::question_quiet`).
        let asked = quiet >= settle::question_quiet(kind, state.printed_since(kind, since))
            && state.asks_in_words();
        !state.finished
            && ((quiet >= needed && (exact || state.awaiting_keys()))
                || asked
                || (drawing && state.awaiting_keys()))
    }

    /// Is the session quiet enough that what its program is blocked in says
    /// where it stands ([`waiting`](Self::waiting))? Never a pipe, one that
    /// has exited, or one whose keys are still going in.
    #[must_use]
    pub fn at_rest(&self) -> bool {
        let state = self.lock();
        state.screen.is_some()
            && !state.finished
            && state.typing_calls == 0
            && state.quiet() >= settle::PROMPT_QUIET
    }

    /// How long after its last probe should the monitor ask the kernel again
    /// what the program is blocked in ([`super::probe`])? `None` for not at
    /// all: a pipe, a session that has exited, or one with nothing to find
    /// out. Every [`PROBE_INTERVAL`] for a terminal a call is waiting on, once
    /// it has been quiet [`PROBE_QUIET`] since the last output or input.
    ///
    /// With nobody waiting, only for a session the model was handed and does
    /// not know to be asking, and less often the longer it has been quiet: an
    /// eighth of its quiet, at most [`UNWATCHED_PROBE_MAX`]. What looks like a
    /// question is probed as soon as a waited-on one; anything else has to be
    /// quiet as long as a question must before it is told of
    /// ([`settle::WAIT_PROMPT_QUIET`]), so a server that logs is never walked
    /// (`docs/performance/idle-cpu.md`).
    #[must_use]
    pub fn probe_interval(&self) -> Option<Duration> {
        let state = self.lock();
        if state.screen.is_none() || state.finished {
            return None;
        }
        let quiet = state.quiet();
        if state.waiters > 0 {
            return (quiet >= PROBE_QUIET).then_some(PROBE_INTERVAL);
        }
        let needed = if state.unseen_prompt_shape() {
            PROBE_QUIET
        } else if state.untold() && !state.waiting_known {
            settle::WAIT_PROMPT_QUIET
        } else {
            return None;
        };
        (quiet >= needed).then(|| (quiet / 8).clamp(PROBE_INTERVAL, UNWATCHED_PROBE_MAX))
    }

    /// Record what the probe saw ([`super::probe::probe`]), waking a waiting
    /// call when it changed.
    pub fn set_probe(&self, probe: Probe) {
        let changed = std::mem::replace(&mut self.lock().probe, probe) != probe;
        if changed {
            self.changed.notify_all();
        }
    }

    /// Capture the session's activity before walking its processes. Pass
    /// this to [`Self::set_probe_for`] when the walk completes.
    #[must_use]
    pub fn probe_epoch(&self) -> u64 {
        self.lock().probe_epoch
    }

    /// Record a probe only if it still describes the same output and input
    /// as when it began. A late busy/read verdict must not hide a newly
    /// printed question or resurrect a read that just consumed input.
    pub fn set_probe_for(&self, epoch: u64, probe: Probe) {
        let changed = {
            let mut state = self.lock();
            state.probe_epoch == epoch && std::mem::replace(&mut state.probe, probe) != probe
        };
        if changed {
            self.changed.notify_all();
        }
    }

    /// The program is about to be typed into: what it draws next answers
    /// the keys — a menu moving its highlight, a line editor echoing — so
    /// the redraws it made on its own until now stop counting towards an
    /// animation ([`Transcript::new_input`]). `typed` is what was written:
    /// whether it reaches a program reading whole lines
    /// ([`super::keys::reaches_line_reader`]) decides if a password prompt
    /// stands.
    pub fn note_input(&self, typed: &[u8]) {
        self.note(typed, false);
    }

    /// Keys typed into Node's own REPL, whose terminal stays raw while a
    /// submitted line is evaluating. Its echo is not a new prompt.
    pub fn note_repl_input(&self, typed: &[u8]) {
        self.note(typed, true);
    }

    fn note(&self, typed: &[u8], node_repl: bool) {
        let mut state = self.lock();
        state.hold_typed_line(typed, node_repl);
        // A password handed over: the program checks it before it says a
        // word (sudo takes seconds), so the call waits for its answer.
        state.awaiting_answer = super::keys::submits_line(typed) && state.password_prompt();
        state.transcript.new_input();
        state.burst_began = None;
        // The read the probe saw is about to take these keys.
        state.probe = Probe::Unknown;
        state.probe_epoch += 1;
        state.last_input = Some(Instant::now());
        // Keys that reach a line reader answer its prompt; text still on
        // the line being edited has not, so a password prompt stands.
        if super::keys::reaches_line_reader(typed) {
            state.input_seq = state.seq;
            // What it reads next is another question.
            state.waiting_known = false;
        }
    }

    /// A call's keys are going in, until the session's writer says that they
    /// are out ([`typed`](Self::typed)). How long that takes is up to the
    /// program: the writer waits for it to read them, and where they fill the
    /// terminal, for room. The last of them is the input its quiet counts
    /// from, for the probe too.
    pub fn typing(&self) {
        let mut state = self.lock();
        state.typing_calls += 1;
        state.probe_epoch += 1;
        state.probe = Probe::Unknown;
    }

    /// One call's keys are all out (the session's writer): once every
    /// call's are, typing ended now.
    pub fn typed(&self) {
        let mut state = self.lock();
        state.typing_calls = state.typing_calls.saturating_sub(1);
        state.probe_epoch += 1;
        state.probe = Probe::Unknown;
        if state.typing_calls == 0 {
            let now = Instant::now();
            state.typed_at = Some(now);
            state.last_input = Some(now);
        }
        drop(state);
        self.changed.notify_all();
    }

    /// Are keys still being typed?
    #[cfg(test)]
    fn is_typing(&self) -> bool {
        self.lock().typing_calls > 0
    }

    /// Record whether the terminal reads a line with echo off — a password
    /// prompt (`pty::spawn::LineMode::hides_input`) — alone: the tests' seam
    /// for one part of what [`set_line_mode`](Self::set_line_mode) records.
    #[cfg(test)]
    fn set_hidden_input(&self, hidden: bool) {
        let changed = std::mem::replace(&mut self.lock().hidden_input, hidden) != hidden;
        if changed {
            self.changed.notify_all();
        }
    }

    /// Is the session at a **password prompt** — its terminal reading a line
    /// with echo off for an answer the program does not have yet, over no
    /// tree the probe sees at work (`IoState::password_prompt`)? What the
    /// report's frame names (`pty::report::Waiting::Password`).
    #[must_use]
    pub fn password_prompt(&self) -> bool {
        self.lock().password_prompt()
    }

    /// Record whether the program reads its terminal **key by key** (raw
    /// mode, not canonical) alone: the tests' seam for one part of what
    /// [`set_line_mode`](Self::set_line_mode) records.
    #[cfg(test)]
    fn set_reading_keys(&self, reading_keys: bool) {
        let changed = {
            let mut state = self.lock();
            std::mem::replace(&mut state.reading_keys, reading_keys) != reading_keys
        };
        if changed {
            self.changed.notify_all();
        }
    }

    /// Record how the program reads its terminal — the monitor reads the
    /// mode off it as output arrives and on every idle poll
    /// (`pty::spawn::line_mode`): key by key ([`LineMode::reads_keys`]), a
    /// line with echo off ([`LineMode::hides_input`]), or whole lines at all
    /// (canonical mode, which no single key gets through). All at once, so a
    /// waiting call never judges the screen by half a mode.
    pub fn set_line_mode(&self, mode: LineMode) {
        let changed = {
            let mut state = self.lock();
            let before = (state.reading_keys, state.hidden_input, state.canonical);
            state.reading_keys = mode.reads_keys();
            state.hidden_input = mode.hides_input();
            state.canonical = Some(mode.canonical);
            before != (state.reading_keys, state.hidden_input, state.canonical)
        };
        if changed {
            self.changed.notify_all();
        }
    }

    /// Does the line under the cursor end with `typed`, the cursor right
    /// after it — text the call typed and a line editor echoed, still
    /// waiting for its Enter ([`Screen::holds_at_cursor`])? Never on the
    /// alternate screen, where a full-screen program inserts what it is
    /// typed rather than holding a line.
    #[must_use]
    pub fn holds_typed(&self, typed: &str) -> bool {
        self.lock()
            .screen
            .as_ref()
            .is_some_and(|screen| !screen.alternate() && screen.holds_at_cursor(typed))
    }

    /// The modes the program set that change what its keys look like —
    /// cursor-key mode, bracketed paste ([`super::keys::encode`]). A pipe
    /// has none.
    #[must_use]
    pub fn modes(&self) -> super::keys::Modes {
        self.lock()
            .screen
            .as_ref()
            .map(Screen::modes)
            .unwrap_or_default()
    }

    /// Block until the session settles (see [`super::settle`]) — or the
    /// call's `cancelled` or `handoff` predicate fires — streaming what the
    /// look will report to `stream(settled, live)` as it builds up
    /// ([`Transcript::take_stream`]): `settled` text to append, `live` rows
    /// that replace the ones streamed last. The call must already be a
    /// waiter ([`begin_wait`](Self::begin_wait), or a launch's
    /// [`waited`](Self::waited) session).
    pub fn wait(
        &self,
        kind: WaitKind,
        since: Mark,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
        handoff: &dyn Fn() -> bool,
        stream: &mut dyn FnMut(&str, &str),
    ) -> WaitEnd {
        let mut streamer = Streamer::default();
        loop {
            let (update, seen) = {
                let mut state = self.lock();
                let now = Instant::now();
                let update = streamer
                    .pace
                    .due(now, state.last_output)
                    .then(|| state.transcript.take_stream());
                let output = state.printed_since(kind, since);
                let last = if output {
                    state.last_output.unwrap_or(since.at)
                } else {
                    since.at
                };
                // The call's own keys: typed a moment apart, the last is the
                // one the screen must have answered.
                let last = state.last_key(since).map_or(last, |key| last.max(key));
                let quiet = now.saturating_duration_since(last);
                let seen = Observation {
                    elapsed: now.saturating_duration_since(since.at),
                    quiet,
                    output,
                    awaiting_keys: state.awaiting_keys(),
                    // Read only once quiet enough to count.
                    asked: quiet >= settle::LINE_QUIET && state.asks_in_words(),
                    reading: state.probe == Probe::Reading,
                    secret: state.password_prompt(),
                    answer_pending: state.answer_pending(),
                    typing: state.typing_calls > 0,
                    full_screen: state.drawing_screen(),
                    undrawn: state.screen.as_ref().is_some_and(Screen::undrawn),
                    since_keys: now.saturating_duration_since(state.screen_answer_began(since)),
                    exited: state.finished,
                    busy: state.probe == Probe::Idle || state.shows_progress(),
                    key_by_key: state.reading_keys,
                };
                (update, seen)
            };
            if let Some(update) = update {
                streamer.send(update, stream);
            }
            if let Some(settled) = settle::settle(kind, timeout, &seen) {
                // One last look, past the pace, so the cell ends where the
                // report begins.
                let update = self.lock().transcript.take_stream();
                streamer.send(update, stream);
                return WaitEnd::Settled(settled);
            }
            if cancelled() {
                return WaitEnd::Cancelled;
            }
            if handoff() {
                return WaitEnd::Handoff;
            }
            // Sleep only when there is nothing to act on — no exit that
            // landed after the observation above — and no longer than an
            // update held for the output to pause has left to wait, so it is
            // sampled in that pause.
            let state = self.lock();
            if seen.exited || !state.finished {
                let poll = streamer
                    .pace
                    .hold_left(Instant::now(), state.last_output)
                    .map_or(WAIT_POLL, |left| {
                        left.clamp(Duration::from_millis(1), WAIT_POLL)
                    });
                let _ = self
                    .changed
                    .wait_timeout(state, poll)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    /// The model's look: the report of everything since the previous look
    /// (see [`super::report`]), for a session in `status`. A report that
    /// covers the exit ([`Status::Exited`], [`Status::Stopped`]) is what makes
    /// the exit *observed*.
    pub fn look(&self, session: &str, status: Status) -> String {
        let mut state = self.lock();
        let screen_view = state.screen_view_now();
        state.screen_view = screen_view;
        // A command that exited inside its launch, having only written lines:
        // its output as data, both ends kept (docs/tools/bash-tools.md). Read
        // before the transcript's look resets what it noticed.
        let data = (matches!(status, Status::Exited(_))
            && !state.looked
            && !state.alternate_used
            && !state.transcript.screen_addressed()
            && !state.transcript.edited_in_place())
        .then(|| {
            state
                .data
                .as_ref()
                .map(|data| data.kept.render(state.log.as_deref()))
        })
        .flatten();
        let update = state.transcript.take_update();
        state.looked_seq = state.seq;
        state.looked = true;
        state.prompt_told = false;
        state.waiting_known = matches!(
            status,
            Status::Running {
                waiting: Waiting::Input | Waiting::Password
            }
        );
        let view = match &state.screen {
            _ if data.is_some() => View::Data {
                text: data.unwrap_or_default(),
            },
            // A full-screen program: its screen, under whatever the main
            // screen printed before it took over (`git commit`'s hints before
            // the editor) — the main screen's lines are not on the alternate
            // one, so nothing is shown twice.
            Some(screen) if screen.alternate() => View::Screen {
                before: update.text,
                omitted: update.omitted_lines,
                snapshot: screen.snapshot(),
            },
            // A program drawing on the main screen (`clear`, a `watch`-style
            // redraw, dialog — see `IoState::screen_view_now`): the screen
            // already holds the recent lines.
            Some(screen) if screen_view => View::Screen {
                before: String::new(),
                omitted: 0,
                snapshot: screen.snapshot(),
            },
            _ => View::Lines {
                text: update.text,
                omitted: update.omitted_lines,
                at: state
                    .screen
                    .as_ref()
                    .map(|screen| screen.cursor_line())
                    .unwrap_or_default(),
            },
        };
        if matches!(status, Status::Exited(_) | Status::Stopped) {
            state.exit_reported = true;
        }
        report::report(session, status, &view)
    }

    /// A waiting call is done (its look taken). Returns `Some(observed)` when
    /// this call must finalize the exit — the monitor left it to the calls,
    /// and this is the last one out — `observed` saying whether a report
    /// covered it.
    pub fn end_wait(&self) -> Option<bool> {
        let mut state = self.lock();
        state.waiters = state.waiters.saturating_sub(1);
        if state.finished && !state.finalized && state.waiters == 0 {
            state.finalized = true;
            return Some(state.exit_reported);
        }
        None
    }
}

/// A waiting call's stream to its running cell ([`SessionIo::wait`]): paced
/// at [`STREAM_INTERVAL`] and sampled at a frame boundary ([`Pace`]), sent
/// only when something changed, the settled text capped at
/// [`STREAM_MAX_BYTES`].
struct Streamer {
    /// When the next update is sampled.
    pace: Pace,
    /// The live rows sent last.
    shown: String,
    /// Settled bytes sent so far.
    settled: usize,
}

impl Default for Streamer {
    fn default() -> Self {
        Self {
            pace: Pace::new(STREAM_INTERVAL),
            shown: String::new(),
            settled: 0,
        }
    }
}

impl Streamer {
    /// Hand `update` to `stream` — unless it changes nothing on screen.
    fn send(&mut self, update: super::transcript::Stream, stream: &mut dyn FnMut(&str, &str)) {
        let settled = if self.settled < STREAM_MAX_BYTES {
            self.settled += update.settled.len();
            update.settled
        } else {
            String::new()
        };
        if settled.is_empty() && update.live == self.shown {
            return;
        }
        stream(&settled, &update.live);
        self.shown = update.live;
    }
}

impl IoState {
    /// How long the program has said nothing to the latest output and input —
    /// the last key of it: while some are still going in, no time at all.
    fn quiet(&self) -> Duration {
        if self.typing_calls > 0 {
            return Duration::ZERO;
        }
        self.last_activity().elapsed()
    }

    /// When the latest output came or input was handed over.
    fn last_activity(&self) -> Instant {
        [self.last_output, self.last_input]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or(self.created)
    }

    /// When the last key typed since `since` went in — now, while some are
    /// still going.
    fn last_key(&self, since: Mark) -> Option<Instant> {
        if self.typing_calls > 0 {
            return Some(Instant::now());
        }
        self.typed_at.filter(|&typed| typed > since.at)
    }

    /// Is the program waiting for keys? The probe's word first
    /// ([`super::probe`]): a thread reading the terminal is waiting wherever
    /// the cursor sits, and a tree that is all at work is busy whatever the
    /// screen shows. Without it, the screen: a program drawing a screen it
    /// takes keys on ([`Self::drawing_screen`] — not a display left reading
    /// whole lines) always looks it; otherwise a prompt by the cursor
    /// ([`Screen::cursor_mid_line`]) or a program reading key by key,
    /// wherever its cursor is — unless the line under the cursor is
    /// **animated** ([`Transcript::cursor_line_animated`]): a progress bar or
    /// a spinner leaves the cursor exactly where a prompt would, and pauses.
    /// Never a pipe.
    fn awaiting_keys(&self) -> bool {
        match self.probe {
            Probe::Reading => self.screen.is_some(),
            Probe::Idle | Probe::Elsewhere => false,
            Probe::Polling | Probe::Unknown => self.screen_awaits_keys(),
        }
    }

    /// Does the **screen** say the program waits for keys — the shape
    /// [`Self::awaiting_keys`] falls back on where the probe leaves the
    /// answer open?
    fn screen_awaits_keys(&self) -> bool {
        // A submitted password can leave its old prompt on screen while
        // terminal controls arrive. Only visible text answers it; a read
        // the probe actually sees still wins in `awaiting_keys`.
        if self.answer_pending() {
            return false;
        }
        // A screen switched to and not drawn on has nothing to answer.
        self.screen.as_ref().is_some_and(|screen| {
            !screen.undrawn()
                && (self.drawing_screen()
                    || (!self.transcript.cursor_line_animated()
                        && ((self.reading_keys && !self.transcript.line_held())
                            || self.prompt_by_cursor(screen))))
        })
    }

    /// Does the program ask something **in words** alone — a question on a
    /// line of its own ([`question::asks`]), the cursor on the empty line
    /// below it, where a line of log leaves it too? They count only where
    /// nothing better can say: the probe blind (`sudo`, no `/proc`), or
    /// seeing no more than a wait on a terminal (`ssh`, `docker run -it`).
    fn asks_in_words(&self) -> bool {
        matches!(self.probe, Probe::Polling | Probe::Unknown) && self.words_ask()
    }

    /// Do the last lines printed ask something? Not once it has been
    /// answered: the answer's echo is the last line then, and a program that
    /// echoes nothing has printed nothing since. Nor over a password still
    /// being checked, a line Node's REPL has not answered, or a display of
    /// the program's progress. Never a pipe.
    fn words_ask(&self) -> bool {
        self.screen.is_some()
            && self.seq > self.input_seq
            && !self.answer_pending()
            && !self.transcript.line_held()
            && !self.shows_progress()
            && question::asks(
                self.transcript
                    .lines_above(question::LOOK_BACK)
                    .iter()
                    .map(String::as_str),
            )
    }

    /// Is the cursor where a prompt leaves it, behind text that is not work
    /// under way ([`question::under_way`]: `checking for gcc... `)?
    /// Hiding the cursor is common to both progress displays and prompt
    /// libraries. Reject it only with evidence of output being updated,
    /// retaining hidden menus and questions after their old rows are erased.
    fn prompt_by_cursor(&self, screen: &Screen) -> bool {
        screen.cursor_mid_line()
            && !self.shows_progress()
            && !question::under_way(&screen.before_cursor())
    }

    /// Positive progress evidence also prevents silence from ending an
    /// input call early while a command behind a relay keeps working.
    fn shows_progress(&self) -> bool {
        self.screen.as_ref().is_some_and(Screen::cursor_hidden)
            && (self.transcript.redrew_above_output() || self.transcript.cursor_line_progress())
    }

    /// Hold one submitted line that began at Node's REPL prompt until its
    /// next prompt, even if the evaluation prints logs. Multiple submitted
    /// lines and lines begun without a prompt (`.editor`) keep their
    /// existing input behavior.
    /// Typeahead and an unhandled Ctrl+C leave an existing hold intact.
    fn hold_typed_line(&mut self, typed: &[u8], node_repl: bool) {
        let (row, col) = self.transcript.cursor();
        let open = self.open_line.filter(|&(open_row, _)| open_row == row);
        let began = open.unwrap_or((row, col));
        if node_repl && open.is_none() && col > 0 && !self.transcript.line_held() {
            let prompt = self.transcript.cursor_prefix();
            if !matches!(prompt.as_str(), "... " | "| ") {
                self.repl_prompt = Some(prompt);
            }
        }
        let enters = typed
            .iter()
            .filter(|&&b| matches!(b, b'\r' | b'\n'))
            .count();
        if enters == 0 {
            self.open_line = Some(began);
            return;
        }
        self.open_line = None;
        let one_line = enters == 1 && matches!(typed.last(), Some(b'\r' | b'\n'));
        if node_repl && one_line && began.1 > 0 && !self.transcript.in_alt_screen() {
            self.transcript.hold_line();
        }
    }

    /// Native Node leaves the terminal raw while top-level await evaluates.
    /// A newline log is not readiness: wait for a fresh primary/continuation
    /// prompt, or the editor banner whose next input has no visible prompt.
    fn answer_repl_line(&mut self) {
        if !self.transcript.line_held() || self.transcript.cursor_on_held_line() {
            return;
        }
        let prefix = self.transcript.cursor_prefix();
        let prompt = matches!(prefix.as_str(), "... " | "| ")
            || self.repl_prompt.as_ref().is_some_and(|p| p == &prefix);
        let editor = prefix.is_empty()
            && self.transcript.previous_line().as_deref()
                == Some("// Entering editor mode (Ctrl+D to finish, Ctrl+C to cancel)");
        if prompt || editor {
            self.transcript.release_line();
        }
    }

    /// Is it for the monitor to tell the model what this session does —
    /// announced, running, no call waiting on it, and no notice since the
    /// model last looked?
    fn untold(&self) -> bool {
        self.announced && self.waiters == 0 && !self.finished && !self.prompt_told
    }

    /// Does the kernel see this session read its terminal without the model
    /// knowing ([`IoState::untold`])? A read is exact, so it needs no
    /// question on the screen, nor any output since the model last looked:
    /// `read answer` prints none, and a command asleep when the model looked
    /// may ask an hour later. But a program that reads for as long as it runs,
    /// a server with a console, is told of once: what it logs beside its read
    /// is no question, so the model's own word that it waits stands until
    /// something is typed.
    fn unseen_read(&self) -> bool {
        self.untold()
            && !self.waiting_known
            && self.screen.is_some()
            && self.probe == Probe::Reading
    }

    /// Might this session be asking something nobody has seen — printed since
    /// the model last looked, and not told of ([`IoState::untold`]) — by the
    /// shape of its screen alone: a prompt by the cursor, a program reading
    /// key by key, a line read with echo off, or a question on a line of its
    /// own? The monitor probes such a session
    /// ([`SessionIo::probe_interval`]) so that
    /// [`SessionIo::take_unseen_prompt`] can tell a question from a program
    /// at work.
    fn unseen_prompt_shape(&self) -> bool {
        self.untold()
            && self.seq > self.looked_seq
            && ((self.screen.is_some() && self.hidden_input && self.seq > self.input_seq)
                || self.screen_awaits_keys()
                || self.words_ask())
    }

    /// Does the look show the **screen** of a program drawing on the main
    /// one? Absolute addressing since the last look turns it on; output that
    /// only edits in place — a backspace, a relative or column move, a
    /// character inserted or deleted (`Transcript::edited_in_place`) — keeps
    /// it, since dialog, once drawn, moves its focus with those alone; and
    /// output of plain lines turns it off, so `clear` then an ordinary
    /// command reads as lines again.
    fn screen_view_now(&self) -> bool {
        if self.transcript.screen_addressed() {
            true
        } else if self.seq > self.looked_seq && !self.transcript.edited_in_place() {
            false
        } else {
            self.screen_view
        }
    }

    /// Where the screen's answer to a call that began at `since` begins:
    /// its last key typed, or — later — the first frame of a screen switched
    /// to since ([`IoState::drawn_at`]): a program that took seconds to draw
    /// anything is watched from its first frame, not reported half-drawn.
    fn screen_answer_began(&self, since: Mark) -> Instant {
        let last_key = self.last_key(since).unwrap_or(since.at);
        self.drawn_at
            .filter(|&drawn| drawn > last_key)
            .unwrap_or(last_key)
    }

    /// Is a program **drawing a screen** it takes keys on — a full-screen
    /// one on the alternate screen, or one that repaints the main screen by
    /// cursor addressing while the terminal reads key by key (`top`)? Such a
    /// program may never go quiet ([`settle::SCREEN_BUSY`]); a command that
    /// addresses the screen for a progress bar (apt's scroll region) reads
    /// whole lines, and is not one — nor is a **display** on the alternate
    /// screen that leaves the terminal reading whole lines (`gh run watch`,
    /// a `tput smcup` loop), since every program that takes keys there turns
    /// line mode off first. A relay holds the terminal raw, so what it
    /// carries still counts; a mode not read yet counts too.
    fn drawing_screen(&self) -> bool {
        self.screen.as_ref().is_some_and(|screen| {
            !screen.undrawn()
                && ((screen.alternate() && !self.reads_lines())
                    || (self.transcript.screen_addressed() && self.reading_keys))
        })
    }

    /// Does the terminal read whole lines — canonical mode, as the monitor
    /// last read it? `false` while the mode is unknown.
    fn reads_lines(&self) -> bool {
        self.canonical == Some(true)
    }

    /// Is the terminal reading a line with echo off — a password prompt?
    /// The probe's word comes first, as for [`Self::awaiting_keys`]: a read it
    /// sees is one, though nothing was printed for it (`read -s`), and a tree
    /// seen all at work, or waiting on nothing that is the terminal, left
    /// echo off for its own reasons (swallowing type-ahead) and asks nothing.
    /// Where it cannot say, the prompt is one the program put up since it was
    /// last typed into: keys just typed reach a program still in its mode,
    /// and until it answers, that is the answer on its way, not a second
    /// prompt. Never a pipe.
    fn password_prompt(&self) -> bool {
        self.screen.is_some()
            && self.hidden_input
            && match self.probe {
                Probe::Reading => true,
                Probe::Idle | Probe::Elsewhere => false,
                Probe::Polling | Probe::Unknown => {
                    self.seq > self.input_seq && !self.answer_pending()
                }
            }
    }

    /// Has a submitted password received no visible answer yet? A line
    /// break, spaces or terminal controls do not establish another prompt,
    /// even if echo remains off while the program checks the password.
    fn answer_pending(&self) -> bool {
        self.awaiting_answer && !self.transcript.answered()
    }

    /// Has the program printed anything new to a call of `kind` that began
    /// at `since`? For a launch or an input, anything since the call began —
    /// the answer to what it did. For a pure wait, anything since the model
    /// last looked: a question asked while the model was deciding to wait is
    /// as new to it as one asked during the wait.
    fn printed_since(&self, kind: WaitKind, since: Mark) -> bool {
        let from = if kind == WaitKind::Wait {
            since.seq.min(self.looked_seq)
        } else {
            since.seq
        };
        self.seq > from
    }

    /// Settle the line each view was left in the middle of. Returns the
    /// transcript's ([`SessionIo::end_output`]).
    fn end_output(&mut self) -> String {
        if let Some(data) = self.data.as_mut() {
            let rest = std::mem::take(&mut data.fold).finish();
            data.kept.push(&rest);
        }
        self.transcript.take_rest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const LONG: Duration = Duration::from_secs(10);

    fn never() -> bool {
        false
    }

    /// Feed `chunks` from a stand-in monitor thread after `delay`.
    fn feed_later(io: &Arc<SessionIo>, delay: Duration, chunks: &'static [&'static [u8]]) {
        let io = Arc::clone(io);
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            for chunk in chunks {
                io.absorb(chunk);
            }
        });
    }

    #[test]
    fn a_tty_session_has_a_screen_and_a_pipe_does_not() {
        assert!(SessionIo::new(true).is_tty());
        assert!(!SessionIo::new(false).is_tty());
        assert!(SessionIo::new(false).screen_text().is_none());
    }

    #[test]
    fn a_session_nobody_waits_on_counts_its_quiet_from_its_last_activity() {
        let io = SessionIo::new(true);
        io.lock().last_output = Some(Instant::now() - Duration::from_secs(5));
        let quiet = io.unwatched_quiet().expect("nobody waits");
        assert!(quiet >= Duration::from_secs(5), "{quiet:?}");

        io.absorb(b"more");
        let quiet = io.unwatched_quiet().expect("nobody waits");
        assert!(quiet < Duration::from_secs(5), "output ends the quiet");

        io.lock().last_output = Some(Instant::now() - Duration::from_secs(5));
        io.note_input(b"y");
        let quiet = io.unwatched_quiet().expect("nobody waits");
        assert!(quiet < Duration::from_secs(5), "so do keys");
    }

    #[test]
    fn a_session_a_call_waits_on_is_watched() {
        let io = SessionIo::new(true);
        io.lock().last_output = Some(Instant::now() - Duration::from_secs(5));
        let _since = io.begin_wait();
        assert_eq!(io.unwatched_quiet(), None, "the call is watching");
        assert_eq!(io.end_wait(), None);
        assert!(io.unwatched_quiet().is_some(), "and then nobody is");
        assert_eq!(
            SessionIo::waited(true).unwatched_quiet(),
            None,
            "a launch's session is waited on from birth"
        );
    }

    #[test]
    fn a_call_that_begins_to_wait_wakes_the_monitor() {
        let io = SessionIo::new(true);
        // No monitor yet: nothing to wake.
        let _since = io.begin_wait();
        assert_eq!(io.end_wait(), None);

        let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&wakes);
        io.set_monitor_wake(Box::new(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }));
        let _since = io.begin_wait();
        assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
        io.wake_monitor();
        assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    #[test]
    fn a_prompt_settles_the_wait_and_the_look_reports_it() {
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        feed_later(&io, Duration::from_millis(30), &[b"Python 3\r\n", b">>> "]);
        let end = io.wait(
            WaitKind::Launch,
            since,
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert_eq!(
            io.look(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                }
            ),
            "Running (session s1, waiting for input)\nPython 3\n>>>"
        );
        assert_eq!(io.end_wait(), None, "nothing to finalize while it runs");
    }

    #[test]
    fn a_screen_switched_to_is_waited_on_until_something_is_drawn_on_it() {
        // btop 1.4 switches to the alternate screen, then probes its GPU
        // before it draws a thing: the launch shows the first frame, not
        // the blank a program never seen drawing reads as after two seconds.
        let io = Arc::new(SessionIo::waited(true));
        io.absorb(b"\x1b[?1049h\x1b[?25l");
        let since = io.origin_mark();
        assert!(
            !io.waiting(WaitKind::Launch, since),
            "nothing to answer yet"
        );
        feed_later(&io, Duration::from_millis(2_500), &[b"\x1b[1;1fCPU  5%"]);
        let began = Instant::now();
        let end = io.wait(
            WaitKind::Launch,
            since,
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(began.elapsed() >= Duration::from_millis(2_500));
        assert!(
            io.look(
                "s",
                Status::Running {
                    waiting: Waiting::Input
                }
            )
            .contains("CPU  5%")
        );
    }

    #[test]
    fn a_first_frame_drawn_late_is_reported_whole() {
        // A frame written in pieces a moment apart, seconds after the switch:
        // two seconds had passed since the call began — the most a screen
        // that never stops drawing is watched — so the first piece settled
        // the call, and the look showed a quarter of the frame. The first
        // frame is watched as long as a first key's answer is.
        let io = Arc::new(SessionIo::waited(true));
        io.absorb(b"\x1b[?1049h\x1b[?25l");
        let since = io.origin_mark();
        feed_later(&io, Duration::from_millis(2_200), &[b"\x1b[1;1Htop half"]);
        feed_later(
            &io,
            Duration::from_millis(2_260),
            &[b"\x1b[20;1Hbottom half"],
        );
        let end = io.wait(
            WaitKind::Launch,
            since,
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        let look = io.look(
            "s",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert!(look.contains("bottom half"), "{look}");
    }

    #[test]
    fn a_screen_drawn_on_the_main_screen_stays_a_screen_while_edited_in_place() {
        // dialog draws its menu on the main screen with absolute addressing,
        // then moves its focus with column moves and colours alone: the
        // next look said "no new output", and the model never learned its
        // Tab had moved the focus to Cancel.
        let io = SessionIo::new(true);
        io.absorb(b"\x1b[H\x1b[2J\x1b[3;5H< \x1b[7mOK\x1b[m >  < Cancel >");
        let running = Status::Running {
            waiting: Waiting::Input,
        };
        assert!(io.look("s", running).contains("Screen ("));
        io.absorb(b"\r\x1b[6C\x1b[mOK\x1b[6C\x1b[7mCancel\x1b[m");
        let look = io.look("s", running);
        assert!(look.contains("Screen ("), "{look}");
        assert!(look.contains("\"Cancel\""), "the focus, named: {look}");
        // Plain lines after it — the program gone, a shell printing — are
        // lines again.
        io.absorb(b"\r\n$ ls\r\nfile.txt\r\n$ ");
        let look = io.look("s", running);
        assert!(!look.contains("Screen ("), "{look}");
    }

    #[test]
    fn typing_is_over_only_once_every_calls_keys_are_out() {
        // A call that ended mid-typing, and the next call's keys behind it:
        // the first batch done is not the second.
        let io = SessionIo::new(true);
        io.typing();
        io.typing();
        io.typed();
        assert!(io.is_typing(), "the second call's keys are still going");
        io.typed();
        assert!(!io.is_typing());
    }

    #[test]
    fn keys_a_program_is_slow_to_read_are_still_being_typed() {
        // A long paste at a program that reads a little at a time: the
        // terminal is full, and the writer waits for room far longer than
        // the pauses between keys take. The prompt on screen is the one they
        // answer, and nothing is asked again before they are in.
        let io = SessionIo::waited(true);
        io.announce();
        io.absorb(b"Name? ");
        io.note_input(b"a long paste");
        io.typing();
        let long_ago = Instant::now() - Duration::from_secs(5);
        let since = Mark {
            at: long_ago,
            seq: 0,
        };
        {
            let mut state = io.lock();
            state.last_output = Some(long_ago);
            state.last_input = Some(long_ago);
        }
        assert_eq!(io.probe_interval(), None, "it reads what is on its way");
        assert!(!io.waiting(WaitKind::Input, since));
        assert_eq!(
            io.wait(
                WaitKind::Input,
                since,
                Duration::ZERO,
                &never,
                &never,
                &mut |_, _| {}
            ),
            WaitEnd::Settled(Settle::Timeout)
        );
        assert_eq!(io.end_wait(), None);
        assert!(!io.take_unseen_prompt(Duration::from_secs(1)));
        assert!(
            io.unwatched_quiet() >= Some(Duration::from_secs(5)),
            "a program that never reads them is still looked in on less often"
        );

        io.typed();
        assert!(
            !io.waiting(WaitKind::Input, since),
            "the quiet counts from the last key"
        );
        io.lock().last_input = Some(long_ago);
        assert!(io.waiting(WaitKind::Input, since));
    }

    #[test]
    fn a_call_waits_for_its_keys_to_be_typed() {
        // Keys go a moment apart (`pty::keys`): a menu that answered the
        // first and went quiet has not answered the rest, so the call looks
        // once the writer has typed the last and the screen has been quiet
        // since.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"\x1b[?1049h> apple\r\n  banana");
        let since = io.begin_wait();
        io.note_input(b"\x1b[B");
        io.typing();
        io.absorb(b"\x1b[H  apple\r\n> banana");
        let writer = {
            let io = Arc::clone(&io);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(900));
                io.typed();
            })
        };
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        let took = started.elapsed();
        writer.join().unwrap();
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(took >= Duration::from_millis(1_300), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    #[test]
    fn a_screen_that_keeps_redrawing_is_answered_within_seconds() {
        // `watch -n 0.1`, a clock, a meter: never quiet, and still a program
        // that takes keys — the call returns its screen after SCREEN_BUSY.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"\x1b[?1049h\x1b[H00.0");
        let since = io.begin_wait();
        let drawer = {
            let io = Arc::clone(&io);
            std::thread::spawn(move || {
                for n in 1..=40 {
                    std::thread::sleep(Duration::from_millis(100));
                    io.absorb(format!("\x1b[H{:02}.{}", n / 10, n % 10).as_bytes());
                }
            })
        };
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        let took = started.elapsed();
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(took >= settle::SCREEN_BUSY, "{took:?}");
        assert!(
            took < settle::SCREEN_BUSY + Duration::from_millis(500),
            "{took:?}"
        );
        assert!(
            io.waiting(WaitKind::Input, since),
            "the report says it takes keys"
        );
        drawer.join().unwrap();
    }

    #[test]
    fn a_main_screen_redrawn_for_keys_is_answered_like_a_full_screen() {
        // `top` repaints the main screen by cursor addressing, reading keys
        // one at a time: the same program as a full-screen one. A command
        // that addresses the screen for a progress bar (apt's scroll region)
        // reads no keys, and is waited out as before.
        for reading_keys in [true, false] {
            let io = Arc::new(SessionIo::new(true));
            io.set_reading_keys(reading_keys);
            io.absorb(b"\x1b[H\x1b[2Jtop - 00.0");
            let since = io.begin_wait();
            let drawer = {
                let io = Arc::clone(&io);
                std::thread::spawn(move || {
                    for n in 1..=30 {
                        std::thread::sleep(Duration::from_millis(100));
                        io.absorb(format!("\x1b[Htop - {:02}.{}", n / 10, n % 10).as_bytes());
                    }
                })
            };
            let end = io.wait(
                WaitKind::Input,
                since,
                Duration::from_millis(2_600),
                &never,
                &never,
                &mut |_, _| {},
            );
            let expected = if reading_keys {
                Settle::Prompt
            } else {
                Settle::Timeout
            };
            assert_eq!(
                end,
                WaitEnd::Settled(expected),
                "reading keys: {reading_keys}"
            );
            drawer.join().unwrap();
        }
    }

    /// The terminal's modes as the monitor reads them off it
    /// (`pty::spawn::line_mode`): a program reading whole lines, one reading
    /// key by key, a relay holding the terminal raw, a password prompt.
    const LINE_MODE: LineMode = LineMode {
        canonical: true,
        echo: true,
        processed_output: true,
    };
    const KEY_BY_KEY: LineMode = LineMode {
        canonical: false,
        echo: false,
        processed_output: true,
    };
    const RELAY: LineMode = LineMode {
        canonical: false,
        echo: false,
        processed_output: false,
    };
    const HIDDEN_LINE: LineMode = LineMode {
        canonical: true,
        echo: false,
        processed_output: true,
    };

    /// `gh run watch`'s frame as it draws it: the alternate screen cleared
    /// from home, the status block, the cursor at the start of the line under
    /// it — and nothing that reads a key.
    const GH_FRAME: &[u8] = b"\x1b[?1049h\x1b[0;0H\x1b[JRefreshing run status every 30 seconds. \
        Press Ctrl+C to quit.\r\n\r\n* v0.7.0 Release \xc2\xb7 36209800650\r\n\r\nJOBS\r\n\
        * build (ID 108313779167)\r\n";

    #[test]
    fn a_display_on_the_alternate_screen_that_reads_whole_lines_asks_nothing() {
        // `gh run watch`: the alternate screen, redrawn every few seconds,
        // and the terminal left in line mode, where no single key reaches the
        // program. A full-screen program that takes keys turns line mode off
        // first; one that leaves it on is a display, and its quiet screen is
        // no prompt, whichever call looks.
        let io = SessionIo::waited(true);
        io.set_line_mode(LINE_MODE);
        io.absorb(GH_FRAME);
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        for kind in [WaitKind::Launch, WaitKind::Input, WaitKind::Wait] {
            assert!(!io.waiting(kind, io.origin_mark()), "{kind:?}");
        }
    }

    #[test]
    fn a_wait_on_a_display_that_reads_whole_lines_rides_it_out() {
        // The reported case: `gh run watch` started in the background, then
        // waited on. Its first frame — never looked at, quiet between
        // redraws — ended the wait within seconds as "waiting for input", and
        // the model killed a command doing exactly what it had asked of it.
        let io = Arc::new(SessionIo::new(true));
        io.set_line_mode(LINE_MODE);
        io.absorb(GH_FRAME);
        std::thread::sleep(settle::WAIT_PROMPT_QUIET);
        let since = io.begin_wait();
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(1_500),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
        let waiting = report::Waiting::of(io.waiting(WaitKind::Wait, since), io.password_prompt());
        let look = io.look("s1", Status::Running { waiting });
        assert!(look.starts_with("Running (session s1)\nScreen ("), "{look}");
    }

    #[test]
    fn a_display_that_reads_whole_lines_is_waited_out_like_a_batch_command() {
        // A full-screen program that never stops drawing takes keys all the
        // while, so a launch returns its screen after SCREEN_BUSY; a display
        // in line mode takes none, and runs on like any command printing as
        // it works. The line mode alone tells the two apart: a key reader, a
        // relay holding the terminal raw, or a mode not read yet all keep the
        // screen answer.
        for (mode, expected) in [
            (Some(LINE_MODE), Settle::Timeout),
            (Some(KEY_BY_KEY), Settle::Prompt),
            (Some(RELAY), Settle::Prompt),
            (None, Settle::Prompt),
        ] {
            let io = Arc::new(SessionIo::waited(true));
            if let Some(mode) = mode {
                io.set_line_mode(mode);
            }
            io.absorb(b"\x1b[?1049h\x1b[H00.0");
            let drawer = {
                let io = Arc::clone(&io);
                std::thread::spawn(move || {
                    for n in 1..=30 {
                        std::thread::sleep(Duration::from_millis(100));
                        io.absorb(format!("\x1b[H{:02}.{}", n / 10, n % 10).as_bytes());
                    }
                })
            };
            let end = io.wait(
                WaitKind::Launch,
                io.origin_mark(),
                Duration::from_millis(2_600),
                &never,
                &never,
                &mut |_, _| {},
            );
            assert_eq!(end, WaitEnd::Settled(expected), "{mode:?}");
            drawer.join().unwrap();
        }
    }

    #[test]
    fn the_alternate_screen_still_asks_whenever_a_key_could_reach_it() {
        // Line mode rules out only a key: a program reading key by key, a
        // relay holding the terminal raw for a program behind it, or a mode
        // not read yet still wait on keys wherever the cursor is; and in line
        // mode a prompt by the cursor, a read the kernel saw, or a line read
        // with echo off are questions still.
        let quiet = |mode: Option<LineMode>, text: &[u8], probe: Option<Probe>| {
            let io = SessionIo::new(true);
            if let Some(mode) = mode {
                io.set_line_mode(mode);
            }
            io.absorb(text);
            if let Some(probe) = probe {
                io.set_probe(probe);
            }
            std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
            io
        };
        for mode in [Some(KEY_BY_KEY), Some(RELAY), None] {
            let io = quiet(mode, GH_FRAME, None);
            assert!(io.waiting(WaitKind::Launch, io.origin_mark()), "{mode:?}");
        }
        let prompt = quiet(Some(LINE_MODE), b"\x1b[?1049h\x1b[HName: ", None);
        assert!(
            prompt.waiting(WaitKind::Launch, prompt.origin_mark()),
            "a prompt by the cursor"
        );
        let read = quiet(Some(LINE_MODE), GH_FRAME, Some(Probe::Reading));
        assert!(
            read.waiting(WaitKind::Launch, read.origin_mark()),
            "a read the kernel saw"
        );
        let secret = quiet(Some(HIDDEN_LINE), GH_FRAME, None);
        assert!(secret.password_prompt(), "a line read with echo off");
        assert!(secret.waiting(WaitKind::Launch, secret.origin_mark()));
    }

    #[test]
    fn a_background_display_that_reads_whole_lines_asks_nothing() {
        // Nobody waits on it, and its screen changed since the model looked:
        // the monitor tells the model of a question it has not seen — but a
        // display in line mode poses none, and is not even probed for one.
        let io = SessionIo::new(true);
        io.announce();
        io.set_line_mode(LINE_MODE);
        io.absorb(GH_FRAME);
        std::thread::sleep(PROBE_QUIET + Duration::from_millis(20));
        assert_eq!(io.probe_interval(), None, "nothing like a question");
        assert!(!io.take_unseen_prompt(Duration::ZERO));
        // The same screen over a key reader is still one to tell of.
        let menu = SessionIo::new(true);
        menu.announce();
        menu.set_line_mode(KEY_BY_KEY);
        menu.absorb(GH_FRAME);
        assert!(menu.take_unseen_prompt(Duration::ZERO));
    }

    #[test]
    fn a_program_waiting_elsewhere_asks_nothing_and_is_not_at_work_either() {
        // An event loop between network calls with `Fetching... ` left open:
        // the kernel sees it wait on a socket, not the terminal
        // (`pty::probe::Probe::Elsewhere`). No prompt — but no busy tree
        // either, so the quiet line still hands an input's call back.
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        io.absorb(b"Fetching... ");
        io.set_probe(Probe::Elsewhere);
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Quiet));
        assert!(!io.waiting(WaitKind::Input, since));
    }

    #[test]
    fn a_program_waiting_elsewhere_poses_no_question_at_all() {
        // Echo left off, a question-shaped line in the background, a screen
        // over a terminal in raw mode: none of it is asked by a program the
        // kernel sees waiting on something other than the terminal.
        let hidden = SessionIo::new(true);
        hidden.absorb(b"Password: ");
        hidden.set_hidden_input(true);
        hidden.set_probe(Probe::Elsewhere);
        assert!(!hidden.password_prompt());
        let background = SessionIo::new(true);
        background.announce();
        background.absorb(b"Continue? ");
        background.set_probe(Probe::Elsewhere);
        assert!(!background.take_unseen_prompt(Duration::ZERO));
        let display = SessionIo::new(true);
        display.set_line_mode(KEY_BY_KEY);
        display.absorb(GH_FRAME);
        display.set_probe(Probe::Elsewhere);
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(!display.waiting(WaitKind::Launch, display.origin_mark()));
    }

    #[test]
    fn the_echo_that_beats_the_wait_still_counts_as_the_answer() {
        // The mark is taken before the input is written: output that lands
        // between the write and the wait still settles the call as a prompt.
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        io.absorb(b">>> 1+1\r\n2\r\n>>> ");
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_launch_waits_from_the_sessions_beginning() {
        // Output that arrived before the launching call began to wait still
        // answers it — the prompt is not mistaken for silence.
        let io = SessionIo::waited(true);
        io.absorb(b"Name? ");
        let started = Instant::now();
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
            started.elapsed() < Duration::from_secs(2),
            "not the line-quiet fallback"
        );
    }

    #[test]
    fn a_waiting_call_streams_what_the_look_will_report() {
        // The running cell shows, as it happens, exactly what the look will
        // hand the model: lines out of the cursor's reach appended once, the
        // rows in reach replaced as they redraw (docs/tools/interactive-shell.md).
        // Each state stays on screen until the call has streamed it
        // (`feed_shown`), so every one of them is a frame of its own.
        let io = Arc::new(SessionIo::new(true));
        let shown = Arc::new(Shown::default());
        let since = io.begin_wait();
        feed_shown(
            &io,
            &shown,
            &[
                (b"Downloading\r\n", "Downloading"),
                (b"  10%", "Downloading\n  10%"),
                (b"\r  50%", "Downloading\n  50%"),
                (b"\r 100%\r\ndone\r\n$ ", "Downloading\n 100%\ndone\n$"),
            ],
        );
        let mut view = String::new();
        let mut live_len = 0;
        let end = io.wait(
            WaitKind::Launch,
            since,
            LONG,
            &never,
            &never,
            &mut |settled, live| {
                live_len = crate::app::apply_tool_screen(&mut view, live_len, settled, live);
                shown.push(&view);
            },
        );
        assert_eq!(
            shown.frames(),
            [
                "Downloading",
                "Downloading\n  10%",
                "Downloading\n  50%",
                "Downloading\n 100%\ndone\n$",
            ],
            "it streamed as the bar moved, each redrawn frame replacing the last"
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert_eq!(view, "Downloading\n 100%\ndone\n$");
        assert_eq!(
            io.look(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                }
            ),
            format!("Running (session s1, waiting for input)\n{view}")
        );
    }

    #[test]
    fn a_redraw_written_in_pieces_never_reaches_the_cell_half_drawn() {
        // npm's spinner writes each frame as a column move, an erase and the
        // glyph — separate writes the monitor can read apart. Sampled between
        // them, the cell showed the line the erase had just blanked: it
        // emptied, fell back to `Running…` and moved the box, frame after
        // frame. A due update waits for the output to pause, which the
        // pieces of one frame never do (`pty::pace`).
        //
        // The pieces are a millisecond apart spent running rather than
        // asleep: a sleep ends when the scheduler gets back to it, which on
        // a loaded runner — macOS's three cores under the whole suite —
        // can come past the pacer's settle and split a frame at a pause
        // that is not there. Spinning does not stop the scheduler taking the
        // writer off its core between the pieces, though, and then the pause
        // is real: the writer times each frame from before its erase to after
        // its glyph, and a half-drawn frame is excused only by a frame that
        // took the pacer's whole settle to write.
        //
        // Nor may the call fall a frame behind. A call kept off its core
        // longer than the pacer holds an update (`pty::pace::MAX_HOLD`)
        // samples the moment it is back, wherever the spinner is, and one
        // back just as a frame began caught it half drawn with no pause at
        // all. So each frame is drawn only once the call has streamed the one
        // before it. That also means every erase finds an update already
        // due, so a pacer that sampled at the first piece would split every
        // frame, not only the unlucky ones.
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        const SPINNER: &str = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏⠋⠙⠹⠸⠼";
        let io = Arc::new(SessionIo::new(true));
        let shown = Arc::new(Shown::default());
        let since = io.begin_wait();
        let done = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicUsize::new(0));
        {
            let io = Arc::clone(&io);
            let shown = Arc::clone(&shown);
            let done = Arc::clone(&done);
            let paused = Arc::clone(&paused);
            std::thread::spawn(move || {
                let mut glyphs = SPINNER.chars();
                let first = glyphs.next().expect("a spinner has frames");
                io.absorb(format!("installing\r\n{first}").as_bytes());
                shown.wait_for(&format!("installing\n{first}"));
                for glyph in glyphs {
                    std::thread::sleep(Duration::from_millis(60));
                    let began = Instant::now();
                    io.absorb(b"\x1b[1G\x1b[0K");
                    let apart = Instant::now() + Duration::from_millis(1);
                    while Instant::now() < apart {
                        std::hint::spin_loop();
                    }
                    io.absorb(glyph.to_string().as_bytes());
                    if began.elapsed() >= crate::pty::pace::FRAME_SETTLE {
                        paused.fetch_add(1, Ordering::SeqCst);
                    }
                    shown.wait_for(&format!("installing\n{glyph}"));
                }
                done.store(true, Ordering::SeqCst);
            });
        }
        let mut view = String::new();
        let mut live_len = 0;
        let end = io.wait(
            WaitKind::Launch,
            since,
            LONG,
            &|| done.load(Ordering::SeqCst),
            &never,
            &mut |settled, live| {
                live_len = crate::app::apply_tool_screen(&mut view, live_len, settled, live);
                shown.push(&view);
            },
        );
        assert_eq!(end, WaitEnd::Cancelled);
        let frames = shown.frames();
        let (drawn, half_drawn): (Vec<&str>, Vec<&str>) =
            frames.iter().map(String::as_str).partition(|frame| {
                frame
                    .strip_prefix("installing\n")
                    .is_some_and(|glyph| glyph.chars().count() == 1)
            });
        let turned: Vec<String> = SPINNER
            .chars()
            .map(|glyph| format!("installing\n{glyph}"))
            .collect();
        assert_eq!(
            drawn, turned,
            "it streamed every frame as the spinner turned"
        );
        let paused = paused.load(Ordering::SeqCst);
        assert!(
            half_drawn.len() <= paused,
            "a frame reached the cell half drawn ({}, with {paused} frames \
             written slower than the settle): {frames:?}",
            half_drawn.len()
        );
    }

    #[test]
    fn lines_out_of_reach_settle_into_the_stream_once() {
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        let lines: String = (1..=60).map(|n| format!("line {n}\r\n")).collect();
        io.absorb(lines.as_bytes());
        io.absorb(b"$ ");
        let mut view = String::new();
        let mut live_len = 0;
        let mut settled_all = String::new();
        let _ = io.wait(
            WaitKind::Launch,
            since,
            LONG,
            &never,
            &never,
            &mut |settled, live| {
                settled_all.push_str(settled);
                live_len = crate::app::apply_tool_screen(&mut view, live_len, settled, live);
            },
        );
        assert!(
            settled_all.starts_with("line 1\nline 2\n"),
            "{settled_all:?}"
        );
        assert!(
            !settled_all.contains("line 60"),
            "the tail is still in reach"
        );
        let report = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert_eq!(
            report,
            format!("Running (session s1, waiting for input)\n{view}")
        );
    }

    #[test]
    fn an_exit_with_nobody_waiting_is_finalized_by_the_monitor() {
        let io = SessionIo::new(true);
        io.absorb(b"bye\r\n");
        assert_eq!(
            io.end_output(),
            "",
            "the finished line went to the stream already"
        );
        assert_eq!(io.exit(), None, "its output is over, and not yet its exit");
        assert_eq!(io.finish(Some(0)), Finish::Now);
        assert_eq!(io.exit(), Some(Some(0)));
    }

    #[test]
    fn a_line_left_unfinished_is_handed_over_once_and_kept_for_the_report() {
        let io = SessionIo::new(true);
        io.absorb(b"one\r\ntwo");
        assert_eq!(io.end_output(), "two\n");
        assert_eq!(io.end_output(), "");
        let _ = io.finish(Some(0));
        assert_eq!(
            io.look("s1", Status::Exited(Some(0))),
            "Exit code: 0\none\ntwo"
        );
    }

    #[test]
    fn an_exit_a_waiting_call_reports_is_observed() {
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        let monitor = {
            let io = Arc::clone(&io);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(30));
                io.absorb(b"done\r\n");
                io.finish(Some(0))
            })
        };
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        assert_eq!(monitor.join().unwrap(), Finish::Waiter);
        // Never looked at before: the whole output, as data.
        assert_eq!(
            io.look("s1", Status::Exited(Some(0))),
            "Exit code: 0\ndone\n"
        );
        assert_eq!(io.end_wait(), Some(true), "the report covered the exit");
        assert_eq!(io.end_wait(), None, "finalized once");
    }

    #[test]
    fn an_exit_the_report_missed_is_finalized_unobserved() {
        // The monitor finishes while the call is between its settle and its
        // look: the call reported the session running, so the exit still owes
        // the model a notice.
        let io = SessionIo::new(true);
        let _ = io.begin_wait();
        assert_eq!(io.finish(Some(0)), Finish::Waiter);
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::No,
            },
        );
        assert_eq!(io.end_wait(), Some(false));
    }

    #[test]
    fn a_waiter_registered_before_it_acts_keeps_an_exit_it_caused() {
        // `kill` ends it, `input` may type `exit` — the exit can land before
        // the call reaches its wait. Registered first, the call still owns it.
        let io = SessionIo::new(true);
        let since = io.begin_wait();
        assert_eq!(io.finish(None), Finish::Waiter, "left to the call");
        let end = io.wait(WaitKind::Wait, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        let _ = io.look("s1", Status::Stopped);
        assert_eq!(io.end_wait(), Some(true), "observed");
        // A launch is a waiter from birth.
        let launched = SessionIo::waited(true);
        assert_eq!(launched.finish(Some(0)), Finish::Waiter);
    }

    #[test]
    fn cancel_and_handoff_end_a_wait() {
        let io = SessionIo::new(true);
        let since = io.begin_wait();
        assert_eq!(
            io.wait(
                WaitKind::Wait,
                since,
                LONG,
                &|| true,
                &never,
                &mut |_, _| {}
            ),
            WaitEnd::Cancelled
        );
        let _ = io.end_wait();
        let since = io.begin_wait();
        assert_eq!(
            io.wait(
                WaitKind::Wait,
                since,
                LONG,
                &never,
                &|| true,
                &mut |_, _| {}
            ),
            WaitEnd::Handoff
        );
        let _ = io.end_wait();
    }

    #[test]
    fn a_wait_times_out() {
        let io = SessionIo::new(true);
        let since = io.begin_wait();
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(60),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
    }

    #[test]
    fn a_full_screen_program_is_looked_at_as_a_screen() {
        let io = SessionIo::new(true);
        io.absorb(b"$ vim\r\n\x1b[?1049h\x1b[H\x1b[2J~\r\n~");
        let look = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert_eq!(
            look,
            "Running (session s1, waiting for input)\n$ vim\n\
             Screen (40x120, cursor at line 2, column 2 \u{2014} \"~\u{2038}\"):\n~\n~",
            "the line typed before the program took over, then its screen"
        );
        // Back on the main screen, the next look is lines again.
        io.absorb(b"\x1b[?1049l$ ");
        let look = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert_eq!(look, "Running (session s1, waiting for input)\n$");
    }

    #[test]
    fn a_pipe_session_has_no_screen_and_never_waits_for_keys() {
        let io = Arc::new(SessionIo::new(false));
        let since = io.begin_wait();
        feed_later(&io, Duration::from_millis(10), &[b"prompt? "]);
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(900),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout), "stdin is /dev/null");
        assert_eq!(
            io.look(
                "s1",
                Status::Running {
                    waiting: Waiting::No
                }
            ),
            "Running (session s1)\nprompt?"
        );
    }

    #[test]
    fn a_pipe_sessions_lines_each_start_at_the_left_edge() {
        // A server's log in the background: read as a terminal's line feed,
        // a pipe's bare `\n` kept the column, so each line began where the
        // one before it ended — and once that passed MAX_LINE_CHARS the
        // newest lines were lost.
        let io = SessionIo::new(false);
        let log: String = (1..=400)
            .map(|n| format!("127.0.0.1 - - \"GET /{n} HTTP/1.1\" 200 -\n"))
            .collect();
        io.absorb(log.as_bytes());
        let look = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::No,
            },
        );
        let mut lines = look.lines();
        assert_eq!(lines.next(), Some("Running (session s1)"));
        assert_eq!(
            lines.next(),
            Some("127.0.0.1 - - \"GET /1 HTTP/1.1\" 200 -")
        );
        assert_eq!(
            lines.last(),
            Some("127.0.0.1 - - \"GET /400 HTTP/1.1\" 200 -")
        );
        assert!(look.lines().all(|line| !line.starts_with(' ')), "{look}");
    }

    #[test]
    fn a_session_still_at_its_prompt_is_waiting_even_when_nothing_new_came() {
        // A poll that saw no new output timed out rather than settling at a
        // prompt — but the program is still sitting at one, and the report
        // must keep saying so (a model told only "Running" polls on).
        let io = SessionIo::new(true);
        io.absorb(b"Full name: ");
        assert!(
            !io.waiting(WaitKind::Input, io.origin_mark()),
            "not while the prompt is still arriving"
        );
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(io.waiting(WaitKind::Input, io.origin_mark()));
        assert!(
            !io.waiting(WaitKind::Wait, io.origin_mark()),
            "a wait that saw the prompt arrive gives it longer"
        );
        // The call that met the prompt reported it; the model polls again.
        look_at(&io);
        let since = io.begin_wait();
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(60),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
        assert!(
            io.waiting(WaitKind::Wait, since),
            "a wait that saw nothing new: it sat at its prompt throughout"
        );
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert!(
            io.waiting(WaitKind::Wait, since),
            "a look does not change where it stands"
        );
        assert_eq!(
            io.look(
                "s1",
                Status::Running {
                    waiting: report::Waiting::of(
                        io.waiting(WaitKind::Wait, since),
                        io.password_prompt()
                    )
                }
            ),
            "Running (session s1, waiting for input)\n\
             (no new output — still at: Full name:)"
        );
    }

    #[test]
    fn a_report_does_not_ask_for_input_while_keys_are_still_being_typed() {
        // A bashsend can reach its budget with paced keys still queued. Its
        // report, bashlist and a zero-budget bashwait must not mistake the
        // old prompt for a request for even more keys.
        let io = SessionIo::new(true);
        io.absorb(b"Ready> ");
        io.lock().last_output = Some(Instant::now() - Duration::from_secs(5));
        let since = io.begin_wait();
        io.note_input(b"\x1b[C");
        io.typing();
        for kind in [WaitKind::Input, WaitKind::Wait] {
            assert!(!io.waiting(kind, since), "{kind:?}: keys are still queued");
        }
    }

    #[test]
    fn a_report_counts_prompt_quiet_from_the_last_delivered_key() {
        let io = SessionIo::new(true);
        io.absorb(b"Ready> ");
        io.lock().last_output = Some(Instant::now() - Duration::from_secs(5));
        let since = io.begin_wait();
        io.note_input(b"\x1b[C");
        io.typing();
        io.typed();
        assert!(
            !io.waiting(WaitKind::Input, since),
            "the program has not had time to answer the last key"
        );
        io.lock().last_input = Some(Instant::now() - settle::PROMPT_QUIET);
        assert!(io.waiting(WaitKind::Input, since));
    }

    #[test]
    fn a_report_of_an_unseen_prompt_waits_for_queued_keys() {
        let io = SessionIo::new(true);
        io.announce();
        io.note_input(b"\x1b[C");
        io.typing();
        io.absorb(b"Ready> ");
        io.lock().last_output = Some(Instant::now() - Duration::from_secs(5));
        assert!(
            !io.take_unseen_prompt(Duration::from_secs(3)),
            "the input already queued can answer this prompt"
        );
        io.typed();
        assert!(
            !io.take_unseen_prompt(Duration::from_secs(3)),
            "the program still needs time to answer the delivered keys"
        );
        io.lock().last_input = Some(Instant::now() - Duration::from_secs(3));
        assert!(io.take_unseen_prompt(Duration::from_secs(3)));
    }

    /// Node's REPL after `await sleep(8000)` was typed at its prompt: the
    /// line echoed, the Enter's bare line break, then nothing until the
    /// promise settles — the terminal raw all the while, and the event
    /// loop's wait holding the terminal (`Probe::Polling`). With the mark the
    /// call typing it began at.
    fn node_awaiting() -> (Arc<SessionIo>, Mark) {
        let io = Arc::new(SessionIo::waited(true));
        io.set_line_mode(KEY_BY_KEY);
        io.absorb(b"Welcome to Node.js v22.22.2.\r\n> ");
        let since = io.mark();
        io.note_repl_input(b"await sleep(8000)\r");
        io.absorb(b"await sleep(8000)\r\r\n");
        (io, since)
    }

    fn quiet_for_a_prompt() {
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(100));
    }

    #[test]
    fn a_line_nodes_repl_has_not_answered_is_no_prompt() {
        // Measured: every call into a top-level await came back `waiting for
        // input` in half a second, and every bashwait after it too — the
        // model could not wait for one. Kernel, mode and cursor are the
        // REPL's at its prompt; what differs is that the line typed at the
        // prompt has had no answer yet.
        let (io, since) = node_awaiting();
        quiet_for_a_prompt();
        assert!(!io.waiting(WaitKind::Input, since), "still evaluating");
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Quiet), "running, not asking");
        io.absorb(b"\x1b[90mundefined\x1b[39m\r\n> ");
        quiet_for_a_prompt();
        assert!(io.waiting(WaitKind::Input, since), "back at its prompt");
    }

    #[test]
    fn a_node_repl_await_keeps_running_after_newline_logs() {
        let (io, _) = node_awaiting();
        for log in [b"starting\r\n".as_slice(), b"tick\r\n"] {
            io.absorb(log);
            for probe in [Probe::Unknown, Probe::Polling] {
                io.set_probe(probe);
                assert!(!io.lock().awaiting_keys(), "a log is no REPL response");
            }
        }
        io.absorb(b"42\r\n> ");
        assert!(
            io.lock().awaiting_keys(),
            "the next prompt answers the line"
        );
        io.absorb(b"\r\n");
        assert!(io.lock().awaiting_keys(), "the prompt released the hold");
    }

    #[test]
    fn a_node_repl_hold_allows_editor_continuations_and_nested_questions() {
        for split in [false, true] {
            let io = SessionIo::waited(true);
            io.set_line_mode(KEY_BY_KEY);
            io.absorb(b"> ");
            if split {
                io.note_repl_input(b".edi");
                io.absorb(b".edi");
                io.note_repl_input(b"tor\r");
                io.absorb(b"tor\r\r\n");
            } else {
                io.note_repl_input(b".editor\r");
                io.absorb(b".editor\r\r\n");
            }
            io.absorb(b"// Entering editor mode (Ctrl+D to finish, Ctrl+C to cancel)\r\n");
            assert!(io.lock().awaiting_keys(), "editor reads at column zero");
            io.note_repl_input(b"const x = 1\r");
            io.absorb(b"const x = 1\r\n");
            assert!(io.lock().awaiting_keys(), "editor accepts the next line");
        }
        let (io, _) = node_awaiting();
        io.absorb(b"... ");
        assert!(io.lock().awaiting_keys(), "incomplete JavaScript continues");
        io.absorb(b"\r\n");
        assert!(io.lock().awaiting_keys(), "continuation releases the hold");

        let (io, _) = node_awaiting();
        io.absorb(b"Name? ");
        assert!(
            io.lock().awaiting_keys(),
            "a nested question has a cursor prompt"
        );
        io.absorb(b"\r\n");
        io.set_probe(Probe::Reading);
        assert!(io.lock().awaiting_keys(), "a proven terminal read wins");
    }

    #[test]
    fn a_node_repl_hold_remembers_a_custom_prompt_across_split_input() {
        let io = SessionIo::waited(true);
        io.set_line_mode(KEY_BY_KEY);
        io.absorb(b"custom> ");
        io.note_repl_input(b"await ");
        io.absorb(b"await ");
        io.note_repl_input(b"x\r");
        io.absorb(b"x\r\r\ncustom> unrelated log\r\n");
        assert!(
            !io.lock().awaiting_keys(),
            "the prompt prefix inside a log is no answer"
        );
        io.absorb(b"42\r\ncustom> ");
        io.absorb(b"\r\n");
        assert!(
            io.lock().awaiting_keys(),
            "the exact prompt released the hold"
        );
    }

    #[test]
    fn a_node26_continuation_releases_the_hold_and_preserves_the_primary_prompt() {
        let io = SessionIo::waited(true);
        io.set_line_mode(KEY_BY_KEY);
        io.absorb(b"> ");
        io.note_repl_input(b"if (true) {\r");
        io.absorb(b"if (true) {\r\r\n| ");
        assert!(
            !io.lock().transcript.line_held(),
            "the continuation is ready"
        );
        io.note_repl_input(b"await x; }\r");
        io.absorb(b"await x; }\r\r\nstarting\r\n");
        assert!(!io.lock().awaiting_keys(), "the continued evaluation runs");
        io.absorb(b"42\r\n> ");
        io.absorb(b"\r\n");
        assert!(
            io.lock().awaiting_keys(),
            "the original prompt released the hold"
        );
    }

    #[test]
    fn a_pure_wait_rides_out_a_line_nodes_repl_has_not_answered() {
        let (io, _) = node_awaiting();
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::No,
            },
        );
        let since = io.begin_wait();
        feed_later(
            &io,
            Duration::from_millis(1500),
            &[b"\x1b[90mundefined\x1b[39m\r\n> "],
        );
        let started = Instant::now();
        let end = io.wait(WaitKind::Wait, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(
            started.elapsed() >= Duration::from_millis(1500),
            "waited for the answer, not the half second a prompt gets"
        );
        io.end_wait();
    }

    #[test]
    fn only_one_line_typed_at_nodes_repl_prompt_waits_for_its_answer() {
        let raw = || {
            let io = SessionIo::waited(true);
            io.set_line_mode(KEY_BY_KEY);
            io
        };
        // `.editor` mode: lines typed at the start of a line, no prompt — its
        // silence is it waiting for the next.
        let io = raw();
        io.absorb(b"> .editor\r\n// Entering editor mode (Ctrl+D to finish, Ctrl+C to cancel)\r\n");
        io.note_repl_input(b"function f() {\r");
        io.absorb(b"function f() {\r\n");
        quiet_for_a_prompt();
        assert!(
            io.waiting(WaitKind::Launch, io.origin_mark()),
            "typed at no prompt"
        );
        // A line typed in two calls began where the first did.
        let io = raw();
        io.absorb(b"\r\n");
        io.note_repl_input(b"function f() {");
        io.absorb(b"function f() {");
        io.note_repl_input(b"\r");
        io.absorb(b"\r\n");
        quiet_for_a_prompt();
        assert!(
            io.waiting(WaitKind::Launch, io.origin_mark()),
            "began at no prompt"
        );
        let io = raw();
        io.absorb(b"> ");
        io.note_repl_input(b"await x");
        io.absorb(b"await x");
        io.note_repl_input(b"\r");
        io.absorb(b"\r\r\n");
        quiet_for_a_prompt();
        assert!(
            !io.waiting(WaitKind::Launch, io.origin_mark()),
            "began at the prompt"
        );
        // Several lines at once: which of them still runs, the screen cannot
        // say.
        let io = raw();
        io.absorb(b"> ");
        io.note_repl_input(b"const x = 1\rawait x\r");
        io.absorb(b"const x = 1\r\r\n");
        quiet_for_a_prompt();
        assert!(
            io.waiting(WaitKind::Launch, io.origin_mark()),
            "several lines"
        );
        // Any other program: a question answered, then lines read with no
        // prompt at all (`How many numbers? 3`, then the numbers).
        let io = raw();
        io.absorb(b"How many numbers? ");
        io.note_input(b"3\r");
        io.absorb(b"3\r\r\n");
        quiet_for_a_prompt();
        assert!(
            io.waiting(WaitKind::Launch, io.origin_mark()),
            "not Node's REPL"
        );
    }

    #[test]
    fn the_wait_for_an_answer_outlasts_typeahead_and_a_swallowed_ctrl_c() {
        // Keys typed while an await runs are buffered by the REPL, not
        // echoed; a Ctrl+C it keeps to itself leaves it evaluating.
        let (io, since) = node_awaiting();
        io.note_repl_input(b"1 + 1\r");
        io.note_repl_input(b"\x03");
        quiet_for_a_prompt();
        assert!(!io.waiting(WaitKind::Input, since));
        io.absorb(b"Uncaught Error: Script execution was interrupted by SIGINT\r\n> ");
        quiet_for_a_prompt();
        assert!(io.waiting(WaitKind::Input, since));
    }

    #[test]
    fn a_background_repl_still_on_its_line_is_not_told_of() {
        let io = SessionIo::new(true);
        io.set_line_mode(KEY_BY_KEY);
        io.absorb(b"> ");
        io.note_repl_input(b"await sleep(8000)\r");
        io.absorb(b"await sleep(8000)\r\r\n");
        io.announce();
        assert!(!io.take_unseen_prompt(Duration::ZERO), "still evaluating");
        io.absorb(b"undefined\r\n> ");
        assert!(io.take_unseen_prompt(Duration::ZERO), "back at its prompt");
    }

    #[test]
    fn a_program_reading_key_by_key_waits_wherever_its_cursor_is() {
        // A menu drawn on the main screen leaves the cursor at the start of
        // a fresh line — no prompt by the cursor rule — but it has put the
        // terminal in raw mode to read single keys: it is waiting on them.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"? Pick a fruit\r\n> Apple\r\n  Banana\r\n");
        io.set_reading_keys(true);
        let started = Instant::now();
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
            started.elapsed() < settle::LINE_QUIET,
            "settled as a prompt, not by the line-quiet fallback"
        );
        assert!(io.waiting(WaitKind::Input, io.origin_mark()));
        // Back to reading lines: the cursor rule decides again.
        io.set_reading_keys(false);
        assert!(!io.waiting(WaitKind::Input, io.origin_mark()));
    }

    /// Feed `chunks` from a stand-in monitor thread, a burst apart.
    fn feed_paced(io: &Arc<SessionIo>, chunks: &'static [&'static [u8]]) {
        let io = Arc::clone(io);
        std::thread::spawn(move || {
            for chunk in chunks {
                std::thread::sleep(BURST_SPAN + Duration::from_millis(50));
                io.absorb(chunk);
            }
        });
    }

    /// The frames a waiting call streamed, for a stand-in monitor to wait on
    /// ([`feed_shown`]).
    #[derive(Default)]
    struct Shown {
        frames: Mutex<Vec<String>>,
        changed: Condvar,
    }

    impl Shown {
        fn push(&self, frame: &str) {
            self.frames.lock().unwrap().push(frame.to_string());
            self.changed.notify_all();
        }

        fn frames(&self) -> Vec<String> {
            self.frames.lock().unwrap().clone()
        }

        /// Block until `frame` is the latest frame streamed, or [`LONG`] has
        /// passed — a stall the test's own assertions then report.
        fn wait_for(&self, frame: &str) {
            let deadline = Instant::now() + LONG;
            let mut frames = self.frames.lock().unwrap();
            while frames.last().is_none_or(|shown| shown != frame) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return;
                }
                frames = self.changed.wait_timeout(frames, left).unwrap().0;
            }
        }
    }

    /// Feed `steps` from a stand-in monitor thread, a burst apart as
    /// [`feed_paced`] does, each chunk written only once the call has
    /// streamed the frame the one before it left on screen. The call samples
    /// the session from its own thread, and a loaded runner can keep that
    /// thread off its core for longer than a burst: a program that had moved
    /// on meanwhile left that frame for nobody to see, and the test looking
    /// for it failed though nothing streamed wrong.
    fn feed_shown(
        io: &Arc<SessionIo>,
        shown: &Arc<Shown>,
        steps: &'static [(&'static [u8], &'static str)],
    ) {
        let io = Arc::clone(io);
        let shown = Arc::clone(shown);
        std::thread::spawn(move || {
            let mut on_screen: Option<&str> = None;
            for &(chunk, frame) in steps {
                std::thread::sleep(BURST_SPAN + Duration::from_millis(50));
                if let Some(previous) = on_screen {
                    shown.wait_for(previous);
                }
                io.absorb(chunk);
                on_screen = Some(frame);
            }
        });
    }

    #[test]
    fn a_line_redrawn_in_place_is_no_prompt() {
        // A progress bar redrawn after a `\r` leaves the cursor after it, as
        // a prompt does — but a line changed in place by burst after burst
        // is an animation, however long it pauses.
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        feed_paced(
            &io,
            &[b" 10% [#---] ", b"\r 20% [##--] ", b"\r 30% [###-] "],
        );
        let end = io.wait(
            WaitKind::Input,
            since,
            Duration::from_millis(1500),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
        assert!(!io.waiting(WaitKind::Input, since));
    }

    #[test]
    fn a_question_after_a_line_redrawn_in_place_is_a_prompt() {
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        feed_paced(
            &io,
            &[b" 10%", b"\r 20%", b"\r 30%", b"\r\nContinue? [Y/n] "],
        );
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(started.elapsed() < settle::LINE_QUIET);
    }

    #[test]
    fn a_redraw_answering_the_keys_just_typed_is_still_a_prompt() {
        // A menu moves its highlight once per key; what it drew before the
        // model typed does not make that one redraw an animation.
        let io = SessionIo::new(true);
        for frame in [
            &b"? Pick: Apple"[..],
            b"\r? Pick: Banana",
            b"\r? Pick: Cherry",
        ] {
            io.absorb(frame);
            std::thread::sleep(BURST_SPAN + Duration::from_millis(50));
        }
        std::thread::sleep(settle::PROMPT_QUIET);
        assert!(
            !io.waiting(WaitKind::Input, io.origin_mark()),
            "redrawn by nobody's keys"
        );
        let since = io.begin_wait();
        io.note_input(b"\x1b[B");
        io.absorb(b"\r? Pick: Durian");
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(started.elapsed() < settle::LINE_QUIET);
    }

    #[test]
    fn typed_text_held_at_the_prompt_is_seen_at_the_cursor() {
        // A line editor echoes what it was typed at its prompt and holds it
        // until Enter; the cursor sits right after it.
        let io = SessionIo::new(true);
        io.absorb(b">>> print(1)");
        assert!(io.holds_typed("print(1)"));
        assert!(!io.holds_typed("print(2)"));
        // A full-screen program inserts what is typed — an editor's buffer
        // line is not a line waiting for Enter.
        let vim = SessionIo::new(true);
        vim.absorb(b"\x1b[?1049h\x1b[Hhello world");
        assert!(!vim.holds_typed("world"));
        assert!(
            !SessionIo::new(false).holds_typed("x"),
            "no screen, no prompt"
        );
    }

    #[test]
    fn a_row_that_merely_ends_like_the_key_holds_nothing() {
        // `1` typed into top: its last row happens to end in `1`, but the
        // cursor is parked at the screen's edge, nowhere near it — the key
        // went to the program, not onto a line waiting for Enter.
        let io = SessionIo::new(true);
        io.absorb(b"   21 root   rt   0 S  0.0  0:00.27 migration/1\x1b[1;120H");
        assert!(!io.holds_typed("1"));
        let io = SessionIo::new(true);
        io.absorb(b">>> x = 1");
        assert!(io.holds_typed("x = 1"), "right after it, it is held");
    }

    #[test]
    fn a_program_seen_reading_its_terminal_waits_with_no_prompt_at_all() {
        // `read x`, `cat`: nothing on screen asks, but the probe saw the read
        // (`pty::probe`) — the launch settles as waiting, briskly.
        let io = Arc::new(SessionIo::waited(true));
        io.set_probe(Probe::Reading);
        let started = Instant::now();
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
            started.elapsed() < settle::LINE_QUIET,
            "not the quiet fallback"
        );
        assert!(io.waiting(WaitKind::Launch, io.origin_mark()));
    }

    #[test]
    fn a_program_seen_at_work_is_busy_whatever_its_screen_shows() {
        // `Working... ` left open over a sleeping command has a prompt's
        // shape, but every process is at work: no prompt (`pty::probe`).
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        io.absorb(b"Working... ");
        io.set_probe(Probe::Idle);
        let end = io.wait(
            WaitKind::Input,
            since,
            Duration::from_millis(1200),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
        assert!(!io.waiting(WaitKind::Input, since));
        // New output makes the verdict stale: the screen decides again.
        io.absorb(b"\r\nContinue? ");
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(io.waiting(WaitKind::Input, since));
    }

    #[test]
    fn a_probe_started_before_new_output_cannot_hide_its_question() {
        let io = SessionIo::new(true);
        io.absorb(b"Working...\r\n");
        // The monitor begins walking /proc here. The command asks a
        // question before that walk finishes reporting its earlier work.
        let epoch = io.probe_epoch();
        io.absorb(b"Continue? [y/N] ");
        io.set_probe_for(epoch, Probe::Idle);
        assert!(
            io.lock().awaiting_keys(),
            "discard the obsolete busy verdict"
        );
        io.set_probe_for(io.probe_epoch(), Probe::Idle);
        assert!(!io.lock().awaiting_keys(), "accept a current verdict");
    }

    #[test]
    fn every_input_boundary_invalidates_an_in_flight_probe() {
        let io = SessionIo::new(true);
        for change in [
            SessionIo::note_input as fn(&SessionIo, &[u8]),
            SessionIo::note_repl_input,
        ] {
            let epoch = io.probe_epoch();
            change(&io, b"answer\r");
            io.set_probe_for(epoch, Probe::Reading);
            assert_eq!(io.lock().probe, Probe::Unknown);
        }
        let epoch = io.probe_epoch();
        io.typing();
        io.set_probe_for(epoch, Probe::Reading);
        assert_eq!(io.lock().probe, Probe::Unknown);
        let epoch = io.probe_epoch();
        io.typed();
        io.set_probe_for(epoch, Probe::Reading);
        assert_eq!(io.lock().probe, Probe::Unknown);
        io.set_probe_for(io.probe_epoch(), Probe::Reading);
        assert_eq!(io.lock().probe, Probe::Reading);
    }

    #[test]
    fn a_command_that_exits_in_its_launch_reports_its_output_as_data() {
        // Tabs and trailing spaces are data a model copies back
        // (docs/tools/bash-tools.md); the transcript is what a person reads, and
        // expands and trims them.
        let io = Arc::new(SessionIo::waited(true));
        io.absorb(b"col1\tcol2   \r\n");
        let _ = io.finish(Some(0));
        let end = io.wait(
            WaitKind::Launch,
            io.origin_mark(),
            LONG,
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Exited));
        assert_eq!(
            io.look("s1", Status::Exited(Some(0))),
            "Exit code: 0\ncol1\tcol2   \n"
        );
    }

    #[test]
    fn a_long_launch_output_keeps_both_ends_and_names_its_log() {
        let io = Arc::new(SessionIo::waited(true));
        io.set_log(std::path::PathBuf::from("/tmp/t/b1.output"));
        for n in 1..=20_000 {
            io.absorb(format!("{n}\r\n").as_bytes());
        }
        let _ = io.finish(Some(0));
        let report = io.look("s1", Status::Exited(Some(0)));
        assert!(report.starts_with("Exit code: 0\n1\n2\n3\n"), "{report}");
        assert!(
            report.contains("lines omitted — the full output is in /tmp/t/b1.output]\n"),
            "{report}"
        );
        assert!(report.ends_with("\n19999\n20000\n"), "{report}");
    }

    #[test]
    fn a_running_programs_long_line_shows_both_ends_and_is_logged_whole() {
        // A server logs one long line of JSON: the report, and the log behind
        // it, stopped at its 8,192nd column.
        for tty in [true, false] {
            let io = SessionIo::new(tty);
            let line: String = (0..5_000).map(|n| format!("{n:04} ")).collect();
            let mut log = String::new();
            for chunk in format!("{line}.\r\nnext\r\n").as_bytes().chunks(1_000) {
                log.push_str(&io.absorb(chunk).1);
            }
            log.push_str(&io.end_output());
            assert!(log == format!("{line}.\nnext\n"), "tty {tty}");
            let report = io.look(
                "s1",
                Status::Running {
                    waiting: Waiting::No,
                },
            );
            assert!(report.starts_with("Running (session s1)\n0000 0001 "));
            assert!(report.contains(" characters omitted]\n"), "{report}");
            assert!(report.ends_with(" 4998 4999 .\nnext"), "{report}");
        }
    }

    #[test]
    fn output_that_moves_back_over_its_lines_keeps_the_transcript() {
        // A multi-line progress display redrawn with cursor-up: the fold,
        // one line at a time, would repeat every redraw — the transcript
        // follows it (docs/tools/interactive-shell.md).
        let io = Arc::new(SessionIo::waited(true));
        io.absorb(b"a\r\nb\r\n\x1b[2Aa!\r\n");
        let _ = io.finish(Some(0));
        assert_eq!(
            io.look("s1", Status::Exited(Some(0))),
            "Exit code: 0\na!\nb"
        );
    }

    #[test]
    fn an_exit_after_a_look_reports_only_what_is_new() {
        // The data view is a launch's one report of everything; a session
        // the model has looked at reports what came since.
        let io = Arc::new(SessionIo::waited(true));
        io.absorb(b"first\r\n");
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::No,
            },
        );
        io.absorb(b"second\r\n");
        let _ = io.finish(Some(0));
        assert_eq!(
            io.look("s1", Status::Exited(Some(0))),
            "Exit code: 0\nsecond"
        );
    }

    #[test]
    fn a_chunk_longer_than_the_transcript_keeps_every_line_in_the_stream() {
        // The stream is the session's log, which a long output's cut names
        // (docs/tools/bash-tools.md): a burst read in one chunk with more lines
        // than the transcript retains lost lines from the middle of it.
        let io = SessionIo::new(true);
        let burst: String = (1..=5000).map(|n| format!("{n}\r\n")).collect();
        let (_, committed) = io.absorb(burst.as_bytes());
        let lines: Vec<&str> = committed.lines().collect();
        assert_eq!(lines.len(), 5000);
        assert_eq!(lines.first(), Some(&"1"));
        assert_eq!(lines.last(), Some(&"5000"));
    }

    #[test]
    fn a_chunk_is_cut_after_every_so_many_line_feeds() {
        let pieces: Vec<&[u8]> = line_slices(b"a\nb\x0bc\x0cd\ne", 2).collect();
        assert_eq!(pieces, [&b"a\nb\x0b"[..], b"c\x0cd\n", b"e"]);
        assert_eq!(line_slices(b"", 2).count(), 0);
        assert_eq!(line_slices(b"no feed", 2).collect::<Vec<_>>(), [b"no feed"]);
    }

    #[test]
    fn a_background_prompt_nobody_saw_is_told_once() {
        let io = SessionIo::new(true);
        io.absorb(b"Port 3000 is in use. Use another? (Y/n) ");
        assert!(
            !io.take_unseen_prompt(Duration::ZERO),
            "a session never announced is its call's to report"
        );
        io.announce();
        assert!(
            !io.take_unseen_prompt(Duration::from_secs(60)),
            "not quiet long enough yet"
        );
        assert!(io.take_unseen_prompt(Duration::ZERO));
        assert!(!io.take_unseen_prompt(Duration::ZERO), "once per prompt");
        // Told and not yet looked at: a program that keeps asking is not
        // told of again until the model has looked.
        io.absorb(b"\r\nUse another? (Y/n) ");
        assert!(!io.take_unseen_prompt(Duration::ZERO));
        // A prompt the model looked at is not news; the next one is.
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert!(!io.take_unseen_prompt(Duration::ZERO));
        io.absorb(b"\r\nready> ");
        assert!(io.take_unseen_prompt(Duration::ZERO));
    }

    #[test]
    fn a_told_prompt_is_seen_once_the_model_looks() {
        // The event loop posts a told prompt's note only while the model has
        // not looked since: a companion call whose look came first already
        // showed it the prompt, and the note would arrive after the answer
        // it asks for (docs/tools/bash-tools.md).
        let io = SessionIo::new(true);
        io.announce();
        io.absorb(b"Use another port? (Y/n) ");
        assert!(io.take_unseen_prompt(Duration::ZERO));
        assert!(!io.prompt_seen(), "told, and not yet looked at");
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        assert!(io.prompt_seen(), "the look showed the model that prompt");
    }

    #[test]
    fn a_background_line_of_output_is_not_a_prompt() {
        // A server's log ends at the start of a line: nothing to answer, and
        // nothing the monitor probes for.
        let log = SessionIo::new(true);
        log.announce();
        log.absorb(b"listening on :3000\r\n");
        assert!(!log.take_unseen_prompt(Duration::ZERO));
        // Nor is a prompt-shaped line the kernel sees a program at work
        // behind: `Compiling... ` left open while the compiler runs.
        let busy = SessionIo::new(true);
        busy.announce();
        busy.absorb(b"Compiling... ");
        busy.set_probe(Probe::Idle);
        assert!(!busy.take_unseen_prompt(Duration::ZERO));
        // A pipe has no prompt to tell of.
        let pipe = SessionIo::new(false);
        pipe.announce();
        pipe.absorb(b"Continue? ");
        assert!(!pipe.take_unseen_prompt(Duration::ZERO));
    }

    /// `output` from a session quiet for `quiet`, the probe having said
    /// `probe`.
    fn quiet_after(output: &[u8], probe: Probe, quiet: Duration) -> SessionIo {
        let io = SessionIo::new(true);
        io.absorb(output);
        io.set_probe(probe);
        io.quiet_for(quiet);
        io
    }

    #[test]
    fn a_question_that_ends_its_line_is_seen_where_the_kernel_cannot_say() {
        // `echo "Continue? [y/N]"; read answer`, under a sudo whose processes
        // the probe may not see or behind an ssh or docker that only passes
        // keys on. The cursor is where any line of log leaves it.
        const ASKS: &[u8] = b"3 files will go.\r\nContinue? [y/N]\r\n";
        let waiting = |io: &SessionIo| io.waiting(WaitKind::Launch, io.origin_mark());
        for probe in [Probe::Unknown, Probe::Polling] {
            let io = quiet_after(ASKS, probe, settle::LINE_QUIET);
            assert!(waiting(&io), "{probe:?}");
            // Words prove less than a cursor left at them.
            let io = quiet_after(ASKS, probe, settle::PROMPT_QUIET * 2);
            assert!(!waiting(&io), "{probe:?}: a line needs a line's quiet");
        }
        // Where the kernel can say, it does.
        for probe in [Probe::Idle, Probe::Elsewhere] {
            let io = quiet_after(ASKS, probe, settle::LINE_QUIET * 5);
            assert!(!waiting(&io), "{probe:?}: a script that asked and went on");
        }
        // A line of log is no question however long it is quiet.
        let io = quiet_after(b"listening on :3000\r\n", Probe::Polling, LONG);
        assert!(!waiting(&io));
        // A program on the alternate screen is judged by its screen.
        let io = quiet_after(
            b"Continue? [y/N]\r\n\x1b[?1049h\x1b[2;1H",
            Probe::Polling,
            LONG,
        );
        io.set_line_mode(LineMode {
            canonical: true,
            echo: true,
            processed_output: true,
        });
        assert!(!waiting(&io));
    }

    #[test]
    fn a_line_left_open_over_work_is_no_prompt() {
        // `checking for gcc... `, `Reading package lists... `: the cursor sits
        // after text, as at a prompt, and under sudo, behind docker run -it
        // and on any system but Linux nothing sees the work behind it. A
        // launch came back asking for input half a second into a build.
        let waiting = |io: &SessionIo| io.waiting(WaitKind::Launch, io.origin_mark());
        for probe in [Probe::Unknown, Probe::Polling] {
            for line in ["Reading package lists... ", "0% [Working]", "⠋ Fetching"] {
                let io = quiet_after(line.as_bytes(), probe, LONG);
                assert!(!waiting(&io), "{probe:?} {line:?}");
            }
            for line in ["Name: ", "Press any key to continue...", "... "] {
                let io = quiet_after(line.as_bytes(), probe, settle::PROMPT_QUIET);
                assert!(waiting(&io), "{probe:?} {line:?}");
            }
        }
        // A read the kernel sees is one whatever was said before it.
        let io = quiet_after(b"Working... ", Probe::Reading, settle::PROMPT_QUIET);
        assert!(waiting(&io));
        // A program that reads key by key does so for keys.
        let io = quiet_after(b"Type to search... ", Probe::Polling, LONG);
        io.set_reading_keys(true);
        assert!(waiting(&io));
        // In the background it raises no notice, and a prompt still does.
        let told = |line: &str| {
            let io = SessionIo::new(true);
            io.announce();
            io.absorb(line.as_bytes());
            io.take_unseen_prompt(Duration::ZERO)
        };
        assert!(!told("checking for gcc... "));
        assert!(told("Overwrite it? "));
    }

    #[test]
    fn a_question_on_its_own_line_is_asked_until_it_is_answered() {
        let waiting = |io: &SessionIo| io.waiting(WaitKind::Input, io.origin_mark());
        // The answer's echo is the last line now.
        let io = quiet_after(b"Continue? [y/N]\r\n", Probe::Polling, LONG);
        io.note_input(b"y\r");
        io.absorb(b"y\r\n");
        io.quiet_for(LONG);
        assert!(!waiting(&io), "answered, and at work on it");
        // Nor is a program that echoes nothing asked again by what it asked
        // before it was typed into…
        let io = quiet_after(b"Continue? [y/N]\r\n", Probe::Polling, LONG);
        io.note_input(b"y\r");
        io.quiet_for(LONG);
        assert!(!waiting(&io), "answered without an echo");
        // …until it asks again.
        io.absorb(b"Please answer y or n\r\n[y/n]\r\n");
        io.quiet_for(LONG);
        assert!(waiting(&io));
        // Text still without its Enter has answered nothing.
        let io = quiet_after(b"Your name:\r\n", Probe::Polling, LONG);
        io.note_input(b"Al");
        io.quiet_for(LONG);
        assert!(waiting(&io));
    }

    #[test]
    fn a_question_on_its_own_line_ends_a_wait() {
        // Asked behind a sudo while the model was deciding to wait: a wait
        // sat out its whole timeout here, ten minutes if it asked for ten.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"working\r\n");
        look_at(&io);
        io.absorb(b"Enter the new name:\r\n");
        io.quiet_for(settle::WAIT_PROMPT_QUIET);
        let since = io.begin_wait();
        let end = io.wait(WaitKind::Wait, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(io.waiting(WaitKind::Wait, since), "and its report says so");
    }

    #[test]
    fn a_background_question_on_its_own_line_is_told_of_once() {
        let io = SessionIo::new(true);
        io.announce();
        io.absorb(b"Port 3000 is in use.\r\nUse another? (Y/n)\r\n");
        std::thread::sleep(PROBE_QUIET);
        assert!(io.probe_interval().is_some(), "the kernel may know better");
        assert!(io.take_unseen_prompt(Duration::ZERO));
        assert!(!io.take_unseen_prompt(Duration::ZERO), "once");
        let busy = SessionIo::new(true);
        busy.announce();
        busy.absorb(b"Is the server up?\r\n");
        busy.set_probe(Probe::Idle);
        assert!(
            !busy.take_unseen_prompt(Duration::ZERO),
            "polling it itself"
        );
    }

    #[test]
    fn a_quiet_background_prompt_is_probed_until_it_is_told() {
        let io = SessionIo::new(true);
        io.announce();
        io.absorb(b"Overwrite? [y/N] ");
        io.quiet_for(PROBE_QUIET);
        assert_eq!(io.probe_interval(), Some(PROBE_INTERVAL));
        assert!(io.take_unseen_prompt(Duration::ZERO));
        assert_eq!(io.probe_interval(), None, "told: nothing left to find out");
    }

    #[test]
    fn a_session_nobody_waits_on_is_probed_ever_less_often() {
        // The probe runs while a call waits. With none waiting it looks for a
        // read nothing on the screen gives away, and leaves alone a session
        // with something to say: a server logging a request a second is never
        // walked, and one idle all day is every ten seconds
        // (docs/performance/idle-cpu.md).
        let every = |io: &SessionIo, quiet| {
            io.quiet_for(quiet);
            io.probe_interval()
        };
        let io = SessionIo::new(true);
        io.announce();
        io.absorb(b"GET / 200\r\n");
        assert_eq!(every(&io, Duration::from_millis(2_900)), None);
        let first = every(&io, settle::WAIT_PROMPT_QUIET).expect("quiet enough");
        assert!(first >= Duration::from_millis(375) && first < Duration::from_millis(400));
        let later = every(&io, Duration::from_secs(40)).expect("still running");
        assert!(later >= Duration::from_secs(5) && later < Duration::from_millis(5_100));
        assert_eq!(
            every(&io, Duration::from_secs(3_600)),
            Some(UNWATCHED_PROBE_MAX)
        );
        // A call that waits is answered by a fresh probe however long the
        // program has been quiet.
        let _since = io.begin_wait();
        assert_eq!(every(&io, Duration::from_secs(3_600)), Some(PROBE_INTERVAL));
        let _ = io.end_wait();
        // Nothing to find out once the model knows that it waits…
        look_waiting(&io);
        assert_eq!(every(&io, Duration::from_secs(60)), None);
        // …until it is typed into.
        io.note_input(b"y\r");
        assert!(every(&io, Duration::from_secs(60)).is_some());
        let _ = io.finish(Some(0));
        assert_eq!(every(&io, Duration::from_secs(60)), None, "over");
        // A session of a call still running is the call's to report.
        let own = SessionIo::new(true);
        assert_eq!(every(&own, Duration::from_secs(60)), None);
    }

    #[test]
    fn a_read_nobody_saw_is_told_of_whatever_the_screen_shows() {
        // `read answer` run in the background with nothing printed, or
        // `sleep 60; read answer` long after the model was told it runs:
        // there is no line to know it by, only the read itself, and the model
        // waited for a command that waited for it.
        let io = SessionIo::new(true);
        io.announce();
        look_at(&io);
        assert!(!io.take_unseen_prompt(Duration::ZERO), "nothing is known");
        io.set_probe(Probe::Reading);
        assert!(io.take_unseen_prompt(Duration::ZERO));
        assert!(!io.prompt_seen(), "told, and not yet looked at");
        assert!(!io.take_unseen_prompt(Duration::ZERO), "once");
        // The report the model then reads says so too: no news…
        look_waiting(&io);
        assert!(io.prompt_seen());
        assert!(!io.take_unseen_prompt(Duration::ZERO));
        // …nor when the program logs beside the read, as a server with a
        // console does: a notice for every request would be a turn for every
        // request.
        io.absorb(b"GET / 200\r\n");
        io.set_probe(Probe::Reading);
        assert!(!io.take_unseen_prompt(Duration::ZERO));
        // Answered, it reads again: that is another question.
        io.note_input(b"y\r");
        io.set_probe(Probe::Reading);
        assert!(io.take_unseen_prompt(Duration::ZERO));
        // A program at work, or waiting elsewhere, asks nothing.
        for probe in [Probe::Idle, Probe::Elsewhere, Probe::Polling] {
            let io = SessionIo::new(true);
            io.announce();
            io.set_probe(probe);
            assert!(!io.take_unseen_prompt(Duration::ZERO), "{probe:?}");
        }
    }

    #[test]
    fn a_program_seen_at_work_outlasts_the_quiet_line() {
        // A command that answered with whole lines and went quiet used to
        // hand its call back after LINE_QUIET whatever it was doing; one the
        // kernel sees at work is working (docs/tools/bash-tools.md), and runs on to
        // the call's timeout.
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        io.absorb(b"compiling\r\n");
        io.set_probe(Probe::Idle);
        let started = Instant::now();
        let end = io.wait(
            WaitKind::Input,
            since,
            settle::LINE_QUIET + Duration::from_millis(600),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
        assert!(started.elapsed() > settle::LINE_QUIET);
    }

    #[test]
    fn a_wait_on_a_key_reader_whose_prompt_was_seen_returns_at_once() {
        // A REPL at the prompt the model's last look already showed: the wait
        // ends in a moment, not at its budget (docs/tools/bash-tools.md).
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b">>> ");
        io.set_reading_keys(true);
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
        let since = io.begin_wait();
        let started = Instant::now();
        let end = io.wait(WaitKind::Wait, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn input_makes_the_verdict_stale_too() {
        let io = SessionIo::new(true);
        io.set_probe(Probe::Reading);
        io.note_input(b"x\r");
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(
            !io.waiting(WaitKind::Input, io.origin_mark()),
            "the read the probe saw has taken the input"
        );
    }

    #[test]
    fn a_password_prompt_ends_a_wait_that_began_after_it() {
        // sudo's retry: `Sorry, try again.` and a fresh prompt, printed
        // between two calls, the terminal reading a hidden line. A pure wait
        // begun after all of it saw no output of its own — it still ends,
        // as a password prompt (docs/tools/interactive-shell.md).
        let io = Arc::new(SessionIo::new(true));
        io.note_input(b"hunter2\r");
        io.absorb(b"\r\nSorry, try again.\r\n[sudo] password for u: ");
        io.set_hidden_input(true);
        let since = io.begin_wait();
        let started = Instant::now();
        let end = io.wait(WaitKind::Wait, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(io.waiting(WaitKind::Wait, since));
        assert!(io.password_prompt());
    }

    #[test]
    fn a_hidden_line_read_is_a_password_prompt_wherever_the_cursor_is() {
        // Asked on a line of its own: no prompt by the cursor, but the
        // terminal's own mode says what it waits for.
        let io = Arc::new(SessionIo::waited(true));
        io.absorb(b"Enter the passphrase on the next line\r\n");
        io.set_hidden_input(true);
        let started = Instant::now();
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
            started.elapsed() < settle::LINE_QUIET,
            "not the quiet fallback"
        );
        assert!(io.password_prompt());
        io.set_hidden_input(false);
        assert!(!io.password_prompt(), "echo back on: the read is over");
    }

    #[test]
    fn a_read_seen_with_echo_off_is_a_password_prompt_that_prints_nothing() {
        // `read -s first; read -s second`: neither says a word, and the
        // second comes right behind the first one's answer. The read itself
        // is what says that a password is wanted.
        let io = SessionIo::waited(true);
        io.set_line_mode(HIDDEN_LINE);
        assert!(!io.password_prompt(), "the mode alone, and nothing printed");
        io.set_probe(Probe::Reading);
        assert!(io.password_prompt());
        io.note_input(b"one\r");
        assert!(!io.password_prompt(), "the answer is on its way");
        io.set_probe(Probe::Reading);
        assert!(io.password_prompt(), "reading again: the next one");
        io.set_probe(Probe::Unknown);
        assert!(
            !io.password_prompt(),
            "blind, silence is the answer checked"
        );
    }

    #[test]
    fn control_output_after_a_password_is_not_another_prompt() {
        // A login can leave echo off while checking a password and emit a
        // line break or terminal controls before its answer. Neither those
        // bytes nor the old prompt still on screen ask for another input.
        for mode in [HIDDEN_LINE, LINE_MODE] {
            for output in [b"\r\n".as_slice(), b"\x1b[0m", b" "] {
                let io = SessionIo::new(true);
                io.absorb(b"Password: ");
                io.set_line_mode(HIDDEN_LINE);
                look_at(&io);
                io.note_input(b"fixture\r");
                io.set_line_mode(mode);
                io.absorb(output);
                let quiet_since = Instant::now() - settle::PROMPT_QUIET;
                io.lock().last_output = Some(quiet_since);
                let since = Mark {
                    at: quiet_since,
                    seq: 1,
                };
                assert!(!io.password_prompt(), "{mode:?}, {output:?}");
                for kind in [WaitKind::Input, WaitKind::Wait] {
                    assert!(!io.waiting(kind, since), "{kind:?}, {mode:?}, {output:?}");
                    assert_eq!(
                        io.wait(kind, since, Duration::ZERO, &never, &never, &mut |_, _| {}),
                        WaitEnd::Settled(Settle::Timeout),
                        "{kind:?}, {mode:?}, {output:?}"
                    );
                }
                io.announce();
                assert!(
                    !io.take_unseen_prompt(Duration::ZERO),
                    "no background prompt: {mode:?}, {output:?}"
                );
            }
        }
    }

    #[test]
    fn a_password_retry_can_reprint_the_same_prompt_or_be_seen_reading() {
        for probe in [Probe::Unknown, Probe::Reading] {
            let io = SessionIo::new(true);
            io.absorb(b"Password: ");
            io.set_line_mode(HIDDEN_LINE);
            io.note_input(b"fixture\r");
            io.absorb(if probe == Probe::Reading {
                b"\r\n"
            } else {
                // Reprinting identical text is still a visible answer.
                b"\rPassword: "
            });
            io.set_probe(probe);
            let quiet_since = Instant::now() - settle::PROMPT_QUIET;
            {
                let mut state = io.lock();
                state.last_output = Some(quiet_since);
                state.last_input = Some(quiet_since);
            }
            assert!(io.password_prompt(), "{probe:?}");
            assert!(io.waiting(WaitKind::Input, io.origin_mark()), "{probe:?}");
        }
    }

    #[test]
    fn keys_the_program_has_not_answered_are_no_second_password_prompt() {
        // Just typed: until the program answers, a terminal still in the
        // prompt's mode is the answer on its way, not a fresh prompt.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"Password: ");
        io.set_hidden_input(true);
        let since = io.begin_wait();
        io.note_input(b"hunter2\r");
        assert!(!io.password_prompt());
        let end = io.wait(
            WaitKind::Input,
            since,
            Duration::from_millis(1000),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
    }

    /// The model looks at the session, as a call's report does.
    fn look_at(io: &SessionIo) {
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::No,
            },
        );
    }

    /// The model looks at the session, and its report says that it waits for
    /// input.
    fn look_waiting(io: &SessionIo) {
        let _ = io.look(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
        );
    }

    #[test]
    fn a_question_the_model_has_not_seen_ends_a_wait_begun_after_it() {
        // Asked after the model's last look and before its wait began — while
        // it was thinking: new to the model, so the wait ends on it as if it
        // had watched it arrive.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"working\r\n");
        look_at(&io);
        io.absorb(b"Proceed? [Y/n] ");
        std::thread::sleep(settle::WAIT_PROMPT_QUIET);
        let since = io.begin_wait();
        let started = Instant::now();
        let end = io.wait(WaitKind::Wait, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(io.waiting(WaitKind::Wait, since));
    }

    #[test]
    fn a_submitted_password_is_waited_on_until_the_program_answers() {
        // sudo checks a password for seconds before it says a word — longer
        // than LINE_QUIET. The call waits for the verdict, not the silence.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"[sudo] password for u: ");
        io.set_hidden_input(true);
        let since = io.begin_wait();
        io.note_input(b"letmein\r");
        // It read the line, turned echo back on, and broke the line.
        io.set_hidden_input(false);
        io.absorb(b"\r\n");
        let verdict = {
            let io = Arc::clone(&io);
            std::thread::spawn(move || {
                std::thread::sleep(settle::LINE_QUIET + Duration::from_millis(500));
                io.set_hidden_input(true);
                io.absorb(b"Sorry, try again.\r\n[sudo] password for u: ");
            })
        };
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        verdict.join().expect("verdict");
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(io.password_prompt());
    }

    #[test]
    fn once_a_password_is_answered_silence_ends_the_call_again() {
        // Accepted: the command's first words are the answer, and a pause
        // after them is the usual quiet line.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"[sudo] password for u: ");
        io.set_hidden_input(true);
        let since = io.begin_wait();
        io.note_input(b"hunter2\r");
        io.set_hidden_input(false);
        io.absorb(b"\r\nresolving dependencies...\r\n");
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Quiet));
        assert!(started.elapsed() < settle::LINE_QUIET + Duration::from_millis(500));
    }

    #[test]
    fn a_hidden_cursor_after_a_password_does_not_report_a_progress_bar_as_input() {
        // sudo's root process leaves the probe blind. Pacman hides the
        // cursor, but its initial 0% frame has not animated yet: its pause
        // used to end bashsend as "waiting for input" after half a second.
        let io = SessionIo::new(true);
        io.absorb(b"[sudo] password for u: ");
        io.set_line_mode(HIDDEN_LINE);
        look_at(&io);
        io.note_input(b"test-password\r");
        io.set_line_mode(RELAY);
        io.absorb(
            b"\r\n\x1b[?25l:: Synchronizing package databases...\r\n\
            omarchy   0.0 B  0.00 B/s --:-- [Co  o  o]   0%",
        );
        // Advance the quiet interval without sleeping; no probe verdict
        // or second frame is needed to reject this false prompt.
        let quiet_since = Instant::now() - settle::WAIT_PROMPT_QUIET;
        io.lock().last_output = Some(quiet_since);
        let since = Mark {
            at: quiet_since,
            seq: 1,
        };
        for (kind, expected) in [
            (WaitKind::Launch, Settle::Timeout),
            (WaitKind::Input, Settle::Timeout),
            (WaitKind::Wait, Settle::Timeout),
        ] {
            assert_eq!(
                io.wait(kind, since, Duration::ZERO, &never, &never, &mut |_, _| {}),
                WaitEnd::Settled(expected),
                "{kind:?}"
            );
            assert!(!io.waiting(kind, since), "{kind:?}: the report agrees");
        }
        io.announce();
        assert!(
            !io.take_unseen_prompt(Duration::ZERO),
            "no background notice"
        );
        io.absorb(b"\r\n\x1b[?25hProceed? [Y/n] ");
        assert!(
            io.take_unseen_prompt(Duration::ZERO),
            "a later question still asks"
        );
    }

    #[test]
    fn hidden_cursor_questions_remain_prompts_behind_a_relay() {
        let mut missed = Vec::new();
        for text in [
            b"Continue? [y/N] ".as_slice(),
            b"Continue? \r\n\x1b[1F\x1b[11G",
            b"Choose:\r\n> alpha\r\n  beta\x1b[2A\x1b[8G",
            // Collapsed menus leave allocated rows behind, but erase the
            // output they held. Neither form of erase is output below a
            // follow-up question.
            b"Choose:\r\n> alpha\r\n  beta\r\n\x1b[3F\x1b[JSelected alpha\r\nContinue? [y/N] ",
            b"Choose:\r\n> alpha\r\n  beta\r\n\x1b[K\x1b[1F\x1b[2K\x1b[1F\x1b[2K\x1b[1F\x1b[2KSelected alpha\r\nContinue? [y/N] ",
            b"Choose:\r\noption\r\x1b[6X\x1b[1FContinue? ",
            b"Choose:\r\noption\r\x1b[6P\x1b[1FContinue? ",
            b"Target: 50%",
            b"CPU quota (%) ",
            b"Select [25%, 50%, 100%]: 50%",
            // A new question need not restore the cursor, or erase the
            // stale bar's suffix to the right of its insertion point.
            b"download [----------] 100%\rContinue? [y/N] ",
            b"download [----------] 100%\r\nContinue? [y/N] ",
        ] {
            let io = SessionIo::new(true);
            io.set_line_mode(RELAY);
            io.absorb(b"\x1b[?25l");
            io.absorb(text);
            if !io.lock().awaiting_keys() {
                missed.push(String::from_utf8_lossy(text).into_owned());
            }
        }
        assert!(missed.is_empty(), "hidden questions missed: {missed:?}");
    }

    #[test]
    fn hidden_progress_requires_evidence_beyond_cursor_visibility() {
        for text in [
            b"omarchy   0.0 B  0.00 B/s --:-- [Co  o  o]   0%".as_slice(),
            b"download [----------] 100%",
            // The last status line is rewritten above a fresh newline,
            // even though there is no nonblank text below it.
            b"omarchy\r\n\x1b[1Fomarchy is up to date\x1b[K",
            b"core\r\nextra\r\n\x1b[2Fcore is up to date\x1b[K",
        ] {
            let io = SessionIo::new(true);
            io.set_line_mode(RELAY);
            io.absorb(b"\x1b[?25l");
            io.absorb(text);
            assert!(!io.lock().awaiting_keys(), "{text:?}");
            look_at(&io);
            assert!(
                !io.lock().awaiting_keys(),
                "still busy after a look: {text:?}"
            );
        }
    }

    #[test]
    fn a_paused_progress_display_waits_past_the_input_quiet_cutoff() {
        // The root-owned command is invisible to the probe. Recognizing
        // its progress should also prevent a two-second early return from
        // bashsend; otherwise a correct label still needs another call.
        let io = SessionIo::new(true);
        io.set_line_mode(RELAY);
        io.note_input(b"y\r");
        io.absorb(b"\x1b[?25ldownload [----------] 0%");
        let quiet_since = Instant::now() - settle::LAUNCH_QUIET;
        {
            let mut state = io.lock();
            state.last_output = Some(quiet_since);
            state.last_input = Some(quiet_since);
        }
        let since = Mark {
            at: quiet_since,
            seq: 0,
        };
        for kind in [WaitKind::Input, WaitKind::Launch] {
            assert_eq!(
                io.wait(kind, since, Duration::ZERO, &never, &never, &mut |_, _| {}),
                WaitEnd::Settled(Settle::Timeout),
                "only the explicit budget ends this wait: {kind:?}"
            );
        }
        io.absorb(b"\r\nContinue? [y/N] ");
        assert!(io.lock().awaiting_keys(), "a later question still wins");
        io.set_probe(Probe::Reading);
        assert!(io.lock().awaiting_keys(), "an observed terminal read wins");
    }

    #[test]
    fn a_hidden_cursor_preserves_other_evidence_that_a_program_takes_input() {
        for (mode, probe, text) in [
            (LINE_MODE, Probe::Reading, b"Question: ".as_slice()),
            (HIDDEN_LINE, Probe::Unknown, b"Password: ".as_slice()),
            (KEY_BY_KEY, Probe::Unknown, b"Choose an item: ".as_slice()),
            (RELAY, Probe::Unknown, b"\x1b[?1049hmenu".as_slice()),
        ] {
            let io = SessionIo::new(true);
            io.set_line_mode(mode);
            io.absorb(b"\x1b[?25l");
            io.absorb(text);
            io.set_probe(probe);
            io.lock().last_output = Some(Instant::now() - settle::PROMPT_QUIET);
            assert!(
                io.waiting(WaitKind::Launch, io.origin_mark()),
                "{mode:?}, {probe:?}"
            );
        }
    }

    #[test]
    fn a_wait_on_unseen_output_hears_the_probe_first() {
        // A prompt-shaped line printed before the wait, over a busy command:
        // settling on the wait's first look would beat the probe, which —
        // asked once the wait begins — sees every process at work.
        let io = Arc::new(SessionIo::new(true));
        look_at(&io);
        io.absorb(b"Working... ");
        std::thread::sleep(settle::WAIT_PROMPT_QUIET);
        let since = io.begin_wait();
        let prober = {
            let io = Arc::clone(&io);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                io.set_probe(Probe::Idle);
            })
        };
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(1500),
            &never,
            &never,
            &mut |_, _| {},
        );
        prober.join().expect("prober");
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
    }

    #[test]
    fn a_question_the_model_has_seen_leaves_a_wait_to_its_timeout() {
        // It was in the last report: the model chose to wait anyway.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"Proceed? [Y/n] ");
        look_at(&io);
        let since = io.begin_wait();
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(1000),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
    }

    #[test]
    fn text_typed_without_its_enter_leaves_the_password_prompt_standing() {
        // The terminal holds a line until Enter: nothing typed before it has
        // reached the program, which is still asking — and says so at once.
        let io = Arc::new(SessionIo::new(true));
        io.absorb(b"[sudo] password for u: ");
        io.set_hidden_input(true);
        let since = io.begin_wait();
        io.note_input(b"hunter2");
        assert!(io.password_prompt());
        let started = Instant::now();
        let end = io.wait(WaitKind::Input, since, LONG, &never, &never, &mut |_, _| {});
        assert_eq!(end, WaitEnd::Settled(Settle::Prompt));
        assert!(
            started.elapsed() < settle::LINE_QUIET,
            "not the quiet fallback"
        );
        io.note_input(b"\r");
        assert!(!io.password_prompt(), "the Enter: the answer is on its way");
    }

    #[test]
    fn a_hidden_line_nobody_reads_is_no_password_prompt() {
        // A script that turns echo off to swallow type-ahead while it works
        // leaves the terminal in a password prompt's mode — but the kernel
        // sees every process at work: busy, not asking (`pty::probe`).
        let io = Arc::new(SessionIo::new(true));
        let since = io.begin_wait();
        io.absorb(b"Installing... ");
        io.set_hidden_input(true);
        io.set_probe(Probe::Idle);
        assert!(!io.password_prompt());
        let end = io.wait(
            WaitKind::Wait,
            since,
            Duration::from_millis(1000),
            &never,
            &never,
            &mut |_, _| {},
        );
        assert_eq!(end, WaitEnd::Settled(Settle::Timeout));
        // Blind again — output made the verdict stale: the mode decides.
        io.absorb(b"\r\nPassword: ");
        assert!(io.password_prompt());
    }

    #[test]
    fn the_monitor_probes_a_quiet_terminal_a_call_waits_on() {
        let io = SessionIo::new(true);
        std::thread::sleep(PROBE_QUIET + Duration::from_millis(20));
        assert_eq!(io.probe_interval(), None, "nobody is waiting");
        let _since = io.begin_wait();
        assert_eq!(io.probe_interval(), Some(PROBE_INTERVAL));
        io.absorb(b"x");
        assert_eq!(io.probe_interval(), None, "output just arrived");
        std::thread::sleep(PROBE_QUIET + Duration::from_millis(20));
        assert_eq!(io.probe_interval(), Some(PROBE_INTERVAL));
        let pipe = SessionIo::waited(false);
        std::thread::sleep(PROBE_QUIET + Duration::from_millis(20));
        assert_eq!(pipe.probe_interval(), None, "a pipe has no terminal");
    }

    #[test]
    fn the_probe_waits_for_the_keys_to_be_typed() {
        // A program between two of the call's keys is blocked reading them:
        // asked then, the kernel would say it waits for input when what it
        // does with the last key is still to come.
        let io = SessionIo::new(true);
        let _since = io.begin_wait();
        io.note_input(b"\x1b[B");
        io.typing();
        std::thread::sleep(PROBE_QUIET + Duration::from_millis(20));
        assert_eq!(io.probe_interval(), None, "keys are still being typed");
        io.typed();
        assert_eq!(io.probe_interval(), None, "the last went in just now");
        std::thread::sleep(PROBE_QUIET + Duration::from_millis(20));
        assert!(io.probe_interval().is_some(), "quiet since the last key");
    }

    #[test]
    fn a_busy_or_finished_or_pipe_session_is_not_waiting() {
        let busy = SessionIo::new(true);
        busy.absorb(b"compiling\r\n");
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(
            !busy.waiting(WaitKind::Input, busy.origin_mark()),
            "a fresh line is no prompt"
        );
        let pipe = SessionIo::new(false);
        pipe.absorb(b"prompt? ");
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(
            !pipe.waiting(WaitKind::Input, pipe.origin_mark()),
            "nothing can type into a pipe"
        );
        let gone = SessionIo::new(true);
        gone.absorb(b"bye? ");
        let _ = gone.finish(Some(0));
        std::thread::sleep(settle::PROMPT_QUIET + Duration::from_millis(50));
        assert!(!gone.waiting(WaitKind::Input, gone.origin_mark()));
    }

    #[test]
    fn a_terminal_query_is_answered_through_absorb() {
        let io = SessionIo::new(true);
        let (replies, _) = io.absorb(b"ab\x1b[6n");
        assert_eq!(replies, b"\x1b[1;3R");
        let (replies, _) = SessionIo::new(false).absorb(b"ab\x1b[6n");
        assert!(replies.is_empty(), "a pipe has no terminal to answer for");
    }

    #[test]
    fn announcing_happens_once() {
        let io = SessionIo::new(true);
        assert!(!io.announced());
        assert!(io.announce());
        assert!(!io.announce(), "the second announce sends nothing");
        assert!(io.announced());
    }
}
