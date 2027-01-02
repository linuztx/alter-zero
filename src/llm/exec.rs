//! The real tool executor — the I/O boundary for shell and filesystem tools
//! (`docs/tools/tools.md`, `docs/architecture/windows.md`). Argument parsing,
//! editing, and result formatting live in [`crate::llm::tools`].
//!
//! Boundary code like `main.rs`/`term.rs`: the process/file I/O is verified by
//! hand and `scripts/smoke.sh`, but the deterministic file operations
//! (read/write/edit round-trips) carry focused tests over temp files.

use std::io::Read;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::tools::{
    self, BashArgs, EditArgs, ReadArgs, TOOL_OUTPUT_MAX_BYTES, ToolCallRequest, ToolOutcome,
    WriteArgs,
};
use crate::background::{BackgroundRegistry, BgOrigin, Handoff, OUTPUT_QUEUE_CHUNKS};
use crate::stream::CancelToken;

/// Runs the model's tool calls. Implemented by [`RealToolExecutor`] in
/// production and by fakes in the agent-loop tests.
pub trait ToolExecutor {
    /// Execute one tool call, returning the model-facing outcome. Never
    /// panics — every failure becomes a non-ok [`ToolOutcome`] the model reads
    /// and can recover from.
    ///
    /// `on_output` is a sink for the tool's **live output** ([`ToolProgress`]):
    /// a streaming tool (`bash`, `bash_session`) calls it as the command runs,
    /// so the TUI can tail the running cell (surfaced as
    /// [`ToolScreen`](crate::stream::StreamEvent::ToolScreen); see
    /// `docs/tools/tool-streaming.md`). A tool that produces its result all at once
    /// (`read`/`write`/`edit`) simply never calls it — the full result still
    /// comes back in the returned [`ToolOutcome`].
    fn execute(
        &self,
        call: &ToolCallRequest,
        cancel: &CancelToken,
        on_output: &mut dyn FnMut(ToolProgress<'_>),
    ) -> ToolOutcome;
}

/// What a running tool reports while it runs — the executor's live sink
/// ([`ToolExecutor::execute`]'s `on_output`), mapped onto the matching
/// [`crate::stream::StreamEvent`] by the agent loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolProgress<'a> {
    /// A command's output as it builds up: `settled` text to append for
    /// good, `live` rows that replace the previous `live` — the line a plain
    /// command is still drawing, the rows a terminal can still redraw
    /// ([`crate::stream::StreamEvent::ToolScreen`],
    /// `docs/tools/interactive-shell.md`).
    Screen { settled: &'a str, live: &'a str },
    /// The call's header, refined
    /// ([`crate::stream::StreamEvent::ToolTitle`]).
    Title(&'a str),
}

/// How often the `bash` runner polls a running child for completion, a cancel,
/// or a timeout — short enough that Esc / a timeout reaps promptly.
const BASH_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The real executor: runs commands under `sh -c` and touches the filesystem in
/// the app's working directory. Stateless — paths resolve against the process
/// cwd, the same trust model as the `!` shell (`docs/input/shell-command.md`).
/// An attached [`BackgroundRegistry`] enables `run_in_background` and the
/// Ctrl+B handoff for `bash` (see `docs/tools/background.md`); without one those
/// resolve as recoverable errors / are unavailable.
#[derive(Debug, Clone, Default)]
pub struct RealToolExecutor {
    background: Option<BackgroundRegistry>,
    /// The launching **subagent**, when this executor runs one's tool calls
    /// (`docs/agents/agent-tool.md`): its `run_in_background` launches carry this
    /// origin into the shared shell list, and the Ctrl+B latch is left alone
    /// (the handoff belongs to the main turn's foreground command — a
    /// subagent's concurrent `bash` must never steal it).
    bg_origin: Option<BgOrigin>,
    /// The terminal-detach helper (`crate::subprocess`): the TUI's own binary,
    /// available as the re-exec fallback tier when the `setsid` binary is
    /// absent (macOS, minimal images) — so `bash` children run with **no
    /// controlling terminal** and a `/dev/tty` password prompt (`sudo`) fails
    /// fast instead of hijacking the TUI. `None` (tests, embedders without
    /// the hook) just shortens the tier chain.
    detach_helper: Option<std::path::PathBuf>,
    /// The active model's image-input support (`ModelConfig::vision`):
    /// `Some(false)` makes an image `read` fail as a recoverable error
    /// instead of attaching pixels the provider would reject with the whole
    /// turn (`docs/tools/tools.md`). `None`/`Some(true)` attach as normal.
    vision: Option<bool>,
    /// The `imagegen` tool's sign-in and output folder, when the backend
    /// offers it (`docs/tools/imagegen.md`). `None` declines a call recoverably —
    /// a model can name a tool it was never offered.
    imagegen: Option<crate::llm::imagegen::ImagegenSetup>,
    /// The images the conversation holds as of the round being answered,
    /// which the backend records each round (`docs/tools/imagegen.md`): what an
    /// `imagegen` call's `num_last_images_to_include` takes the newest of.
    /// Empty when nothing records them.
    conversation_images: crate::llm::imagegen::ConversationImages,
}

impl RealToolExecutor {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach the shared background registry (the production path — `main.rs`
    /// threads it through the backend). See `docs/tools/background.md`.
    #[must_use]
    pub fn with_background(mut self, registry: BackgroundRegistry) -> Self {
        self.background = Some(registry);
        self
    }

    /// Attribute this executor's background launches to a **subagent**
    /// (`docs/agents/agent-tool.md`): its `run_in_background` shells join the same
    /// shared list — stacking into the footer count — tagged with the
    /// launcher, while the Ctrl+B handoff latch stays untouched (it belongs
    /// to the main turn's foreground command).
    #[must_use]
    pub fn with_background_origin(mut self, origin: BgOrigin) -> Self {
        self.bg_origin = Some(origin);
        self
    }

    /// Route `bash` children through the terminal-detach helper (production —
    /// `main.rs` resolves its own binary once at startup and the backend
    /// copies it off the registry). See `crate::subprocess`.
    #[must_use]
    pub fn with_detach_helper(mut self, helper: Option<std::path::PathBuf>) -> Self {
        self.detach_helper = helper;
        self
    }

    /// Tell the executor the active model's image-input support (the backend
    /// copies it off its `ModelConfig`). See `docs/tools/tools.md`.
    #[must_use]
    pub fn with_vision(mut self, vision: Option<bool>) -> Self {
        self.vision = vision;
        self
    }

    /// Run `imagegen` calls with this sign-in and output folder — the
    /// backend copies its own on, when it offers the tool
    /// (`docs/tools/imagegen.md`).
    #[must_use]
    pub fn with_imagegen(mut self, setup: Option<crate::llm::imagegen::ImagegenSetup>) -> Self {
        self.imagegen = setup;
        self
    }

    /// Read the conversation's images from `images`, the handle the backend
    /// records each round's request into (`docs/tools/imagegen.md`).
    #[must_use]
    pub fn with_conversation_images(
        mut self,
        images: crate::llm::imagegen::ConversationImages,
    ) -> Self {
        self.conversation_images = images;
        self
    }
}

impl ToolExecutor for RealToolExecutor {
    fn execute(
        &self,
        call: &ToolCallRequest,
        cancel: &CancelToken,
        on_output: &mut dyn FnMut(ToolProgress<'_>),
    ) -> ToolOutcome {
        let background = self.background.as_ref();
        let origin = self.bg_origin.as_ref();
        // The calls to a running session, one tool per action
        // (docs/tools/bash-tools.md), all through the one runner.
        let session = |parsed: Result<SessionCall, String>,
                       on_output: &mut dyn FnMut(ToolProgress<'_>)| {
            match parsed {
                Ok(session) => run_session(session, cancel, background, origin, on_output),
                Err(e) => arg_error(e),
            }
        };
        match call.name.as_str() {
            tools::SHELL_TOOL => run_shell(
                &call.arguments,
                cancel,
                background,
                origin,
                self.detach_helper.as_deref(),
                on_output,
            ),
            #[cfg(unix)]
            tools::BASH_SEND_TOOL => session(
                tools::parse_args::<tools::SendArgs>(&call.arguments).map(SessionCall::send),
                on_output,
            ),
            name if name == session_wait_tool() => session(
                tools::parse_args::<tools::WaitArgs>(&call.arguments).map(SessionCall::wait),
                on_output,
            ),
            name if name == session_kill_tool() => session(
                tools::parse_args::<tools::KillArgs>(&call.arguments).map(SessionCall::kill),
                on_output,
            ),
            #[cfg(unix)]
            tools::BASH_LIST_TOOL => run_list(background),
            #[cfg(windows)]
            tools::POWERSHELL_LIST_TOOL => run_list(background),
            #[cfg(unix)]
            tools::BASH_SESSION_TOOL_NAME => session(
                tools::parse_args::<tools::SessionArgs>(&call.arguments).map(SessionCall::legacy),
                on_output,
            ),
            "read" => run_read(&call.arguments, self.vision, cancel),
            "write" => run_write(&call.arguments),
            "edit" => run_edit(&call.arguments),
            crate::llm::imagegen::IMAGEGEN_TOOL_NAME => match &self.imagegen {
                Some(setup) => crate::llm::imagegen::run_imagegen(
                    &call.arguments,
                    setup,
                    self.vision,
                    &self.conversation_images,
                    cancel,
                ),
                None => ToolOutcome::error(crate::llm::imagegen::UNAVAILABLE),
            },
            other => ToolOutcome::error(format!("unknown tool: {other}")),
        }
    }
}

/// The model-facing result of a `bash` call started in the background on a
/// **pipe** — where no terminal could be had (docs/tools/bash-tools.md) — what the
/// tool result says (the cell shows the fixed backgrounded row instead): the
/// session id `bashwait`/`bashkill` take back, the log to `read` mid-run,
/// and the promise of the final output. See `docs/tools/background.md`.
#[must_use]
pub fn background_launch_text(task: &crate::background::LaunchedTask) -> String {
    let wait = session_wait_tool();
    let kill = session_kill_tool();
    format!(
        "Command running in the background as session {}. Its output streams to {} — \
         {wait} checks on it, {kill} stops it.\n\
         You will be notified with the final output when it finishes.",
        task.id,
        task.output_path.display(),
    )
}

/// The model-facing result of a `bash` call started in the background — in
/// a terminal of its own, so a question it asks can be answered
/// (docs/tools/bash-tools.md).
#[must_use]
pub fn tty_background_launch_text(task: &crate::background::LaunchedTask) -> String {
    format!(
        "Command started in the background as session {}. Its output streams to {} — \
         bashwait checks on it, bashsend types into it, bashkill stops it.\n\
         You will be notified with its final output when it exits.",
        task.id,
        task.output_path.display(),
    )
}

/// The model-facing result of a **Ctrl+B handoff** of a command that had
/// not yet settled: the user moved it on, the session keeps running, and the
/// model can come back to it (docs/tools/bash-tools.md).
#[must_use]
pub fn tty_handoff_text(task: &crate::background::LaunchedTask) -> String {
    format!(
        "The user moved this command to the background while it was running — \
         it has not failed and keeps running as session {}. Its output streams \
         to {} — bashwait checks on it, bashsend types into it, and bashkill \
         stops it once you no longer need it. Do not run the command again.",
        task.id,
        task.output_path.display(),
    )
}

/// The model-facing result of a **Ctrl+B handoff** — the *user* moved a
/// foreground `bash` call to the background mid-run. Unlike
/// [`background_launch_text`] (a background launch the model asked for),
/// the model here requested a foreground run and expects the full output in
/// this result — so the text must say who moved it and steer the model off
/// waiting, or it treats the acknowledgement as an anomaly and re-reads the
/// log round after round. The launch facts (the log, the completion promise)
/// are embedded verbatim so the two variants can never drift. See
/// `docs/tools/background.md`.
#[must_use]
pub fn background_handoff_text(task: &crate::background::LaunchedTask) -> String {
    format!(
        "The user moved this command to the background while it was running — \
         it has not failed and keeps running there, so its remaining output \
         will not arrive in this result.\n\
         {}\n\
         Do not run the command again, and do not wait for it by repeatedly \
         reading the log — continue with the rest of the task, or end the turn.",
        background_launch_text(task),
    )
}

/// The session that the result of a launch names, read back from any of the
/// texts above: what auto mode's reviewer knows the command by when it ends
/// (`docs/tools/permissions.md` *The session so far*).
pub(crate) fn launch_text_session(told: &str) -> Option<&str> {
    let (_, named) = told.split_once(" as session ")?;
    named.split_once('.').map(|(id, _)| id)
}

const fn session_wait_tool() -> &'static str {
    if cfg!(windows) {
        tools::POWERSHELL_WAIT_TOOL
    } else {
        tools::BASH_WAIT_TOOL
    }
}

const fn session_kill_tool() -> &'static str {
    if cfg!(windows) {
        tools::POWERSHELL_KILL_TOOL
    } else {
        tools::BASH_KILL_TOOL
    }
}

/// A one-tool argument-parse error → a model-facing failure outcome.
fn arg_error(err: String) -> ToolOutcome {
    ToolOutcome::error(err)
}

/// `bash` (`docs/tools/bash-tools.md`): run the command in a **terminal of its
/// own** ([`run_tty`]) and return once it exits, stops to wait for input, or
/// its `wait` passes — the command still running then goes on as a session.
/// `wait: 0` (or the old `run_in_background`, or a trailing `&`) starts it in
/// the background. Where no terminal can be had — off Unix, no `setsid` and
/// no helper, no registry to hold a session — the command runs on a pipe
/// instead ([`run_piped`]), reporting the same frames.
fn run_shell(
    arguments: &str,
    cancel: &CancelToken,
    background: Option<&BackgroundRegistry>,
    origin: Option<&BgOrigin>,
    detach_helper: Option<&Path>,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
) -> ToolOutcome {
    let args: BashArgs = match tools::parse_args(arguments) {
        Ok(a) => a,
        Err(e) => return arg_error(e),
    };
    // A Ctrl+B pressed before this command started belongs to nothing — drop
    // it so it can't instantly background us (docs/tools/background.md). The latch
    // is the MAIN turn's alone: a subagent's executor (origin set) leaves it
    // for the foreground command it actually belongs to.
    if let Some(registry) = background
        && origin.is_none()
    {
        registry.clear_background_request();
    }
    if let Some(registry) = background
        && let Some(outcome) = run_tty(&args, cancel, registry, origin, on_output)
    {
        return outcome;
    }
    run_piped(&args, cancel, background, origin, detach_helper, on_output)
}

/// `bash` on a **pipe** — the fallback where no terminal can be had
/// (docs/tools/bash-tools.md): stdin `/dev/null`, combined stdout+stderr folded
/// the way a terminal would show it and kept with both ends ([`PipeOutput`]),
/// streamed as it arrives so the TUI tails the running cell
/// (`docs/tools/tool-streaming.md`), framed as codex does (`Exit code: N` +
/// output). A `wait` that passes hands the command to the background
/// registry, still running, as a session; with no registry to hold it, it is
/// stopped there.
fn run_piped(
    args: &BashArgs,
    cancel: &CancelToken,
    background: Option<&BackgroundRegistry>,
    origin: Option<&BgOrigin>,
    detach_helper: Option<&Path>,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
) -> ToolOutcome {
    // Nowhere to keep a background command: a `wait: 0` is refused, while a
    // trailing `&` runs as written — the shell backgrounds it, and the reap
    // below stops it (and says so) when the command exits.
    let explicit_background = args.explicit_background();
    let background_launch = if cfg!(windows) {
        explicit_background
    } else {
        args.background()
    };
    let command = match background {
        Some(registry) if background_launch => {
            // A trailing `&` would background it twice: the task's shell
            // would exit at once and its reap stop what it started.
            return match registry.launch_from(
                &if cfg!(windows) {
                    std::borrow::Cow::Borrowed(args.command.as_str())
                } else {
                    args.command()
                },
                args.description.clone(),
                true,
                origin.cloned(),
            ) {
                Ok(task) => {
                    ToolOutcome::backgrounded(task.id.clone(), background_launch_text(&task))
                }
                Err(err) => ToolOutcome::error(err),
            };
        }
        None if explicit_background => {
            return ToolOutcome::error(
                "a background launch is not available here — give the command a wait instead",
            );
        }
        _ => args.command.as_str(),
    };
    let wait = Duration::from_millis(args.wait_ms());

    // Group + terminal membership come from `subprocess::spawn_detached_in`
    // (stdio too — stdin null, stdout/stderr piped): the child leads its own
    // process group (pgid == pid — a command that forks or backgrounds a
    // grandchild leaves it running, and only a **group** kill reaps the whole
    // tree) and has **no controlling terminal** — a `/dev/tty` password
    // prompt (`sudo`) errors at once instead of hijacking the TUI (see
    // `crate::subprocess`, docs/tools/tools.md).
    let mut child = match crate::subprocess::spawn_detached_in(
        detach_helper,
        crate::subprocess::tool_shell(),
        command,
    ) {
        Ok(child) => child,
        Err(err) => return ToolOutcome::error(crate::subprocess::launch_error(&err, command)),
    };

    // The poll loop below folds the output's chunks in arrival order
    // ([`PipeOutput`]) and streams the running cell through `on_output`.
    let chunk_rx = crate::subprocess::read_output(&mut child);

    let mut output = PipeOutput::new(TOOL_OUTPUT_MAX_BYTES);
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        // Absorb what output is available right now — a few chunks at a
        // time, so a printer faster than the fold cannot keep the loop from
        // looking at Esc and the call's wait below.
        for chunk in chunk_rx.try_iter().take(OUTPUT_QUEUE_CHUNKS) {
            output.absorb(&chunk, on_output);
        }
        if cancel.is_cancelled() {
            crate::subprocess::kill_process_group(&mut child);
            // The interrupt path owns the UI; return a terse outcome (the loop
            // discards it — the channel is already swapped). The readers end
            // with the command.
            return ToolOutcome::error("Interrupted by user")
                .with_error_kind(crate::stream::ToolErrorKind::Interrupted);
        }
        // Ctrl+B — or the model's own `wait` passing: hand the run off to
        // the background registry mid-flight. It replays what we already read
        // (as read) and keeps streaming from our pipe channel, which the
        // reader threads keep feeding. A
        // subagent's executor never consumes the Ctrl+B latch — that targets
        // the main turn's command (or its agent group's wait loop), not
        // whatever bash a subagent happens to be running concurrently.
        let handoff =
            origin.is_none() && background.is_some_and(BackgroundRegistry::take_background_request);
        let waited_out = start.elapsed() >= wait;
        if let Some(registry) = background
            && (handoff || waited_out)
        {
            let task = registry.adopt_from(
                command,
                args.description.clone(),
                (true, origin.cloned()),
                Handoff {
                    child,
                    chunk_rx,
                    prior: output.into_raw(),
                    started: start,
                },
            );
            if handoff {
                return ToolOutcome::backgrounded(task.id.clone(), background_handoff_text(&task));
            }
            // The report is the adopted session's own first look, so the
            // next one — a `bashwait` — carries only what is new.
            let running = crate::pty::report::Status::Running {
                waiting: crate::pty::report::Waiting::No,
            };
            let report = registry.session(&task.id).map_or_else(
                || {
                    crate::pty::report::report(
                        &task.id,
                        running,
                        &crate::pty::report::View::Data {
                            text: String::new(),
                        },
                    )
                },
                |session| session.io.look(&task.id, running),
            );
            return ToolOutcome::ok(report.clone()).with_context(format!(
                "{report}\n{}",
                if cfg!(windows) {
                    format!(
                        "[Use powershellwait to check session {}, or powershellkill to stop it.]",
                        task.id
                    )
                } else {
                    crate::pty::report::continued_note(&task.id)
                }
            ));
        }
        if waited_out {
            crate::subprocess::kill_process_group(&mut child);
            timed_out = true;
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            // Wait briefly for the next chunk (so we tail promptly) or wake to
            // re-poll the cancel/timeout above — or to send an update held for
            // the output to pause; `Disconnected` (both readers done before
            // the child is reaped) just paces the re-poll.
            Ok(None) => match chunk_rx.recv_timeout(output.poll_interval()) {
                Ok(chunk) => output.absorb(&chunk, on_output),
                // A quiet moment still delivers what the pacing held back.
                Err(mpsc::RecvTimeoutError::Timeout) => output.stream(on_output, false),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    output.stream(on_output, false);
                    std::thread::sleep(BASH_POLL_INTERVAL);
                }
            },
            Err(err) => {
                crate::subprocess::kill_process_group(&mut child);
                return ToolOutcome::error(format!("error waiting on command: {err}"));
            }
        }
    };
    // Even on a clean exit, reap any process the command backgrounded: it
    // stops with the command. The model is told when there was one (`server
    // &`): it would otherwise go looking for what it started
    // (docs/tools/bash-tools.md).
    let stranded = crate::subprocess::kill_process_group(&mut child) && !timed_out;
    // Take what the readers have not handed over yet, then settle the line
    // still being drawn (never newline-terminated) so `on_output` has seen it
    // all.
    crate::subprocess::rest_of_output(chunk_rx, |chunk| output.absorb(chunk, on_output));
    let combined = output.finish(on_output);

    if timed_out {
        let body = tools::format_exec_output(None, &combined);
        return ToolOutcome::error(format!(
            "command timed out after {} ms and was stopped — nothing here can keep it running \
             past its wait\n{body}",
            wait.as_millis()
        ))
        .with_error_kind(crate::stream::ToolErrorKind::TimedOut);
    }
    let exit_code = status.as_ref().and_then(std::process::ExitStatus::code);
    let ok = status
        .as_ref()
        .is_some_and(std::process::ExitStatus::success);
    let output = tools::format_exec_output(exit_code, &combined);
    // A process the command left running, stopped by the reap above: the
    // model is told, pointed at a background launch — its own `bash` call
    // with `wait: 0`.
    let context = stranded.then(|| format!("{}\n\n{}", output.trim_end(), tools::REAPED_NOTE));
    ToolOutcome {
        output,
        ok,
        truncated: false,
        background: None,
        image: None,
        image_withheld: false,
        tasks: None,
        context,
        // The status the frame above names, as data (docs/sessions/rollout-records.md).
        exit_code,
        error_kind: None,
        note: None,
        started_by_user: false,
    }
}

/// `bash` in a terminal of its own (`docs/tools/bash-tools.md`): start the command
/// and wait for it to **settle** — exit, stop at a prompt, or pass its `wait`
/// (`pty::settle`: a quiet command is not a waiting one). A command that
/// finished reports its whole output as data, exactly what a pipe returned
/// (`pty::session`'s data view); one still running is announced to the event
/// loop (the footer, the ↓ manager) and reported under its session's frame,
/// for `bashsend`/`bashwait`/`bashkill` to continue. `wait: 0` starts it in
/// the background at once. Esc takes the session down with the call — it
/// never outlived it; Ctrl+B (the main turn's alone) hands it to the
/// background as it stands.
///
/// `None` when no terminal can be given to the command here — the caller
/// runs it on a pipe instead.
fn run_tty(
    args: &BashArgs,
    cancel: &CancelToken,
    registry: &BackgroundRegistry,
    origin: Option<&BgOrigin>,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
) -> Option<ToolOutcome> {
    use crate::background::TtyLaunchError;
    use crate::pty::report::{Status, Waiting};
    use crate::pty::session::WaitEnd;
    use crate::pty::settle::{Settle, WaitKind};
    let background = args.background();
    let command = args.command();
    let launch = match registry.launch_tty(
        &command,
        args.description.clone(),
        origin.cloned(),
        background,
    ) {
        Ok(launch) => launch,
        Err(TtyLaunchError::NoTerminal(_)) => return None,
        Err(TtyLaunchError::Refused(err)) => return Some(ToolOutcome::error(err)),
    };
    let (task, io) = (launch.task, launch.io);
    if background {
        return Some(ToolOutcome::backgrounded(
            task.id.clone(),
            tty_background_launch_text(&task),
        ));
    }
    // The session was created with this call as its waiter, so even a
    // command that exits before the wait below begins leaves its exit here.
    let handoff = || origin.is_none() && registry.take_background_request();
    // The running cell shows what the report will say as it builds up —
    // settled lines appended, the rows in reach redrawn in place.
    let on_output =
        &mut |settled: &str, live: &str| on_output(ToolProgress::Screen { settled, live });
    let end = io.wait(
        WaitKind::Launch,
        io.origin_mark(),
        Duration::from_millis(args.wait_ms()),
        &|| cancel.is_cancelled(),
        &handoff,
        on_output,
    );
    let outcome = match end {
        WaitEnd::Cancelled => {
            registry.kill(&task.id);
            ToolOutcome::error("Interrupted by user")
                .with_error_kind(crate::stream::ToolErrorKind::Interrupted)
        }
        WaitEnd::Handoff => {
            registry.announce(&task.id);
            ToolOutcome::backgrounded(task.id.clone(), tty_handoff_text(&task))
        }
        WaitEnd::Settled(Settle::Exited) => {
            let code = io.exit().flatten();
            let report = io.look(&task.id, Status::Exited(code));
            let context = super::left_behind::note(&command, io.stranded())
                .map(|note| format!("{}\n\n{note}", report.trim_end()));
            ToolOutcome {
                ok: code == Some(0),
                context,
                exit_code: code,
                ..ToolOutcome::ok(report)
            }
        }
        WaitEnd::Settled(settled) => {
            registry.announce(&task.id);
            let at_prompt =
                settled == Settle::Prompt || io.waiting(WaitKind::Launch, io.origin_mark());
            let report = io.look(
                &task.id,
                Status::Running {
                    waiting: Waiting::of(at_prompt, io.password_prompt()),
                },
            );
            // Where the command goes next, said once, when it first outlives
            // a call — in the model's text only; the cell's state row says it
            // for the user.
            let context = format!("{report}\n{}", crate::pty::report::continued_note(&task.id));
            ToolOutcome::ok(report).with_context(context)
        }
    };
    registry.leave(&task.id, &io);
    Some(outcome)
}

/// What the model is told of the end of a session a call finds over, beyond
/// its exit code: who stopped it, or else what its `command` left behind
/// (`left_behind::note`).
fn ended_note(
    stopper: Option<crate::background::Stopper>,
    io: &crate::pty::session::SessionIo,
    command: &str,
) -> Option<&'static str> {
    use crate::background::Stopper;
    use crate::pty::report::{AGENT_STOPPED_NOTE, USER_STOPPED_NOTE};
    match stopper {
        Some(Stopper::User) => Some(USER_STOPPED_NOTE),
        Some(Stopper::Agent) => Some(AGENT_STOPPED_NOTE),
        None => super::left_behind::note(command, io.stranded()),
    }
}

/// One call to a running session, whichever tool made it
/// (`docs/tools/bash-tools.md`): `bashsend` types and waits briefly for the
/// answer, `bashwait` only waits, `bashkill` stops — and the legacy
/// `bash_session` any mix of the three.
struct SessionCall {
    id: String,
    /// What to type (`pty::keys` notation); `None` for a pure wait or a kill.
    input: Option<String>,
    kill: bool,
    /// How long to wait for the session to settle.
    wait: Duration,
}

impl SessionCall {
    #[cfg(unix)]
    fn send(args: tools::SendArgs) -> Self {
        Self {
            id: args.session_id,
            input: Some(args.input),
            kill: false,
            wait: Duration::from_millis(tools::SEND_WAIT_MS),
        }
    }

    fn wait(args: tools::WaitArgs) -> Self {
        let wait = Duration::from_millis(args.wait_ms());
        Self {
            id: args.session_id,
            input: None,
            kill: false,
            wait,
        }
    }

    fn kill(args: tools::KillArgs) -> Self {
        Self {
            id: args.session_id,
            input: None,
            kill: true,
            wait: Duration::ZERO,
        }
    }

    #[cfg(unix)]
    fn legacy(args: tools::SessionArgs) -> Self {
        let wait = Duration::from_millis(args.timeout_ms());
        Self {
            id: args.session_id,
            input: args.input,
            kill: args.kill,
            wait,
        }
    }
}

/// A call to a running session (`docs/tools/bash-tools.md`): type into it, wait on
/// it, or stop it — then report what it printed since the model's last look,
/// under the frame saying where it stands. Works on every shell the registry
/// holds: a terminal session takes typed input, a pipe task only a `<C-c>`
/// (as `SIGINT`). Esc stops the *waiting*, never the session — it outlived
/// its launch, and the ↓ manager is where the user stops it.
fn run_session(
    call: SessionCall,
    cancel: &CancelToken,
    background: Option<&BackgroundRegistry>,
    origin: Option<&BgOrigin>,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
) -> ToolOutcome {
    use crate::pty::keys::{
        bare_key, encode, html_escaped, is_interrupt, leaves_line_open, parse_input,
        strip_output_codes, typed_tail,
    };
    use crate::pty::report::{
        EMPTY_INPUT_NOTE, HTML_ESCAPED_NOTE, NOT_KILLED_NOTE, Status, UNSUBMITTED_NOTE,
        WAIT_ENDED_NOTE, Waiting, dropped_codes_note,
    };
    use crate::pty::session::WaitEnd;
    use crate::pty::settle::{Settle, WaitKind};
    let Some(registry) = background else {
        return ToolOutcome::error(format!(
            "there are no sessions here — run the command with {}",
            tools::SHELL_TOOL
        ));
    };
    let id = call.id.trim();
    let caller = origin.map(|origin| origin.agent_id.as_str());
    // The header names the command the call goes to
    // (docs/tools/interactive-shell.md).
    let title = |command: &str| {
        tools::session_title(
            command,
            call.input.as_deref(),
            call.kill && call.input.is_some(),
        )
    };
    // A waiter from here on, before anything is done to the session: its exit
    // is this call's to report, be it the command's own or brought about by
    // what the call does — typing `exit`, a kill (`pty::session`).
    let Some(session) = registry.join(id, caller) else {
        // Ended while the model was writing this call, before any note could
        // tell it: the call reports the exit, and that note is not owed.
        if let Some(exit) = registry.claim_exit(id, caller) {
            on_output(ToolProgress::Title(&title(&exit.command)));
            return exit_report(&call, id, &exit);
        }
        let ended = registry.ended(id);
        return ToolOutcome::error(unknown_session_text(
            id,
            &registry.sessions(),
            ended.as_ref().map(|ended| (ended, caller)),
        ));
    };
    let io = &session.io;
    let mut parts = parse_input(call.input.as_deref().unwrap_or_default());
    // A key named alone with its brackets forgotten (`F3`, `Esc`) is that
    // key to a full-screen program, which reads every keystroke as a command
    // — at a line prompt the name may be the answer (docs/tools/interactive-shell.md).
    if io.modes().full_screen
        && let Some(key) = call.input.as_deref().and_then(bare_key)
    {
        parts = vec![crate::pty::keys::InputPart::Key(key)];
    }
    // Codes a terminal writes to programs are no keys: a program would take
    // them as typing (docs/tools/interactive-shell.md).
    let dropped = strip_output_codes(&mut parts);
    // A secret is typed as text, whatever its characters: its placeholder is
    // expanded here, inside the text runs the key notation left — never
    // before it, where a value holding `\n`, `<Up>` or `&lt;` would be read
    // as keys — and a placeholder naming nothing stored refuses the call
    // before a key is typed (docs/slash-commands/secrets.md).
    if let Some(secrets) = registry.secrets() {
        let refused = secrets.with(|store| {
            let refusal = store.refusal_for(parts.iter().filter_map(|part| match part {
                crate::pty::keys::InputPart::Text(text) => Some(text.as_str()),
                crate::pty::keys::InputPart::Key(_) => None,
            }));
            if refusal.is_some() {
                return refusal;
            }
            for part in &mut parts {
                if let crate::pty::keys::InputPart::Text(text) = part
                    && let std::borrow::Cow::Owned(expanded) = store.expand(text)
                {
                    *text = expanded;
                }
            }
            None
        });
        if let Some(refusal) = refused {
            return ToolOutcome::error(refusal);
        }
    }
    on_output(ToolProgress::Title(&title(&session.command)));
    let on_output =
        &mut |settled: &str, live: &str| on_output(ToolProgress::Screen { settled, live });
    let cancelled = || cancel.is_cancelled();
    // The report says that the session is over, and so owes the caller no
    // note of it — unless the user interrupted the call, whose answer no
    // model then reads (docs/tools/bash-tools.md *One notice per exit*).
    let tell_exit = || {
        if !cancelled() {
            session.tell_exit();
        }
    };
    // It exited before the call has done a thing to it, and the call reports
    // that, as one that finds it gone does.
    let over = || {
        let exit = crate::background::ClaimedExit {
            io: std::sync::Arc::clone(io),
            command: session.command.clone(),
            code: io.exit()?,
            stopper: registry.stopper(id),
        };
        let report = exit_report(&call, id, &exit);
        tell_exit();
        registry.retract_shell_notices(id, caller);
        Some(report)
    };
    if let Some(report) = over() {
        return report;
    }
    if !parts.is_empty() && !io.is_tty() && !is_interrupt(&parts) {
        return ToolOutcome::error(format!(
            "session {id} has no terminal to type into — it runs on a pipe (its stdin is \
             /dev/null); you can still wait on it with bashwait, send <C-c> with bashsend, \
             or stop it with bashkill"
        ));
    }
    let since = io.mark();
    // Ctrl+B on a waiting call just ends the wait — the session is already
    // in the background; only the main turn's call answers the latch.
    if origin.is_none() {
        registry.clear_background_request();
    }
    let handoff = || origin.is_none() && registry.take_background_request();
    let end = if parts.is_empty() {
        // A bare kill has nothing to wait for before it; a bare wait waits —
        // from where the session stands now, not where it was last seen.
        (!call.kill).then(|| {
            registry.look_again(Some(id));
            io.wait(
                WaitKind::Wait,
                since,
                call.wait,
                &cancelled,
                &handoff,
                on_output,
            )
        })
    } else {
        if io.is_tty() {
            // What the screen shows, and what only the terminal knows: whether
            // the program reads key by key, and who it is.
            let mut modes = io.modes();
            modes.key_by_key = registry.line_mode(id).is_some_and(|mode| !mode.canonical);
            modes.reader = registry.reader(id);
            let chunks = encode(&parts, modes);
            if let Err(err) = registry.send_input(id, chunks) {
                return over().unwrap_or_else(|| ToolOutcome::error(err));
            }
        } else {
            #[cfg(unix)]
            registry.interrupt(id);
        }
        // Input then `kill` (the legacy tool) means "type this, then end
        // it": the answer is given its chance to land before the kill — and
        // a command it ends by itself reports its own exit.
        Some(io.wait(
            WaitKind::Input,
            since,
            call.wait,
            &cancelled,
            &handoff,
            on_output,
        ))
    };
    // Where the session stands now: at a prompt even when the wait ended on
    // its timeout (a poll that saw nothing new), since the report must keep
    // saying so.
    let kind = if parts.is_empty() {
        WaitKind::Wait
    } else {
        WaitKind::Input
    };
    let at_prompt =
        matches!(end, Some(WaitEnd::Settled(Settle::Prompt))) || io.waiting(kind, since);
    let waiting = Waiting::of(at_prompt, io.password_prompt());
    // A `kill` sent with an answer the program met by asking for more is
    // not carried out: the program is waiting on the model, not done.
    let typed = !parts.is_empty();
    let spare = call.kill && typed && at_prompt;
    let interrupted = || {
        ToolOutcome::error("Interrupted by user")
            .with_error_kind(crate::stream::ToolErrorKind::Interrupted)
    };
    let status = match end {
        Some(WaitEnd::Cancelled) => return interrupted(),
        Some(WaitEnd::Settled(Settle::Exited)) => Status::Exited(io.exit().flatten()),
        _ if call.kill && !spare => {
            stop_session(registry, id, io, on_output);
            if cancelled() {
                return interrupted();
            }
            Status::Stopped
        }
        _ => Status::Running { waiting },
    };
    let report = io.look(id, status);
    if !matches!(status, Status::Running { .. }) {
        tell_exit();
    }
    // The look showed the model whatever the session was asking: a `… is
    // waiting for input` note still on the board would only reach it after
    // this answer. After the look, not before it — a note the loop posts
    // later finds the prompt seen and is not posted at all
    // (docs/tools/bash-tools.md *One notice per exit*).
    registry.retract_shell_notices(id, caller);
    // What the model is told beyond the report — never the cell, which shows
    // what happened (its state row says where the session stands).
    let note = match status {
        Status::Running { .. } if spare => Some(NOT_KILLED_NOTE),
        Status::Running { .. } if matches!(end, Some(WaitEnd::Handoff)) => Some(WAIT_ENDED_NOTE),
        Status::Running { .. } if call.input.as_deref() == Some("") => Some(EMPTY_INPUT_NOTE),
        Status::Exited(_) => ended_note(registry.stopper(id), io, &session.command),
        // Typed text without its Enter, still sitting on the line being
        // edited: a terminal in line mode holds it for the program, and a
        // line editor (a REPL's readline, in raw mode) shows it echoed at its
        // prompt with the cursor right after it.
        Status::Running { .. }
            if leaves_line_open(&parts)
                && (registry.line_mode(id).is_some_and(|mode| mode.canonical)
                    || typed_tail(&parts).is_some_and(|tail| io.holds_typed(tail))) =>
        {
            Some(UNSUBMITTED_NOTE)
        }
        _ => None,
    };
    let escaped = html_escaped(call.input.as_deref().unwrap_or_default());
    let notes: Vec<String> = escaped
        .then(|| HTML_ESCAPED_NOTE.to_string())
        .into_iter()
        .chain((!dropped.is_empty()).then(|| dropped_codes_note(&dropped)))
        .chain(note.map(str::to_string))
        .collect();
    ToolOutcome {
        ok: !matches!(status, Status::Exited(code) if code != Some(0)),
        context: (!notes.is_empty()).then(|| format!("{report}\n{}", notes.join("\n"))),
        // The call that saw the session exit records how (docs/sessions/rollout-records.md).
        exit_code: match status {
            Status::Exited(code) => code,
            _ => None,
        },
        ..ToolOutcome::ok(report)
    }
}

/// A call to a session whose `exit` came before it could act — it ended while
/// the model was writing the call, so no note had told the model yet, or as
/// the call named it (`docs/tools/bash-tools.md` *One notice per exit*). The look
/// covers the exit, as a call that saw it happen reports it: what the command
/// printed since the model's last look under its exit code — and, for the
/// model alone, who stopped the session, or what the command left behind, and
/// what became of the call's own keys or kill.
fn exit_report(call: &SessionCall, id: &str, exit: &crate::background::ClaimedExit) -> ToolOutcome {
    use crate::pty::report::{EXITED_BEFORE_INPUT_NOTE, EXITED_BEFORE_KILL_NOTE, Status};
    let report = exit.io.look(id, Status::Exited(exit.code));
    let typed = call.input.as_deref().is_some_and(|input| !input.is_empty());
    let notes: Vec<&str> = [
        ended_note(exit.stopper, &exit.io, &exit.command),
        typed.then_some(EXITED_BEFORE_INPUT_NOTE),
        (call.kill && !typed).then_some(EXITED_BEFORE_KILL_NOTE),
    ]
    .into_iter()
    .flatten()
    .collect();
    ToolOutcome {
        ok: exit.code == Some(0),
        context: (!notes.is_empty()).then(|| format!("{report}\n{}", notes.join("\n"))),
        exit_code: exit.code,
        ..ToolOutcome::ok(report)
    }
}

/// How long a stop gives the command to end by itself (`docs/tools/bash-tools.md`):
/// half after the `SIGINT` a person's Ctrl+C sends, half after the `SIGTERM`
/// every daemon handles, before its terminal is hung up. A `docker compose
/// up` stopped with `SIGKILL` alone leaves its containers running.
pub const KILL_GRACE: Duration = Duration::from_secs(2);

/// How long the `SIGHUP` of a closing terminal gets, sent to what ignored the
/// two before it. An interactive shell heeds nothing else, and `docker run
/// -it … bash` passes that on: killed outright, it leaves the container
/// running. Last, and on its own, because a Go program dies of one where it
/// stands — `docker compose` halfway through stopping its containers.
#[cfg(unix)]
const HANGUP_GRACE: Duration = Duration::from_millis(500);

/// Stop a session the way a person would, then make sure
/// (`docs/tools/bash-tools.md`): `SIGINT` to everything in it, then `SIGTERM`, each
/// given half of [`KILL_GRACE`] to end it, then the `SIGHUP` a closed terminal
/// sends — a program seen waiting at a prompt after one, winding nothing down,
/// gets the next half a second later (`WaitKind::Stop`) — and `SIGKILL` for
/// whatever is left, the session's whole process tree included.
///
/// Esc does not cut it short: the program has had its signal, and one rushed
/// through the rest of them loses the time it needs to clean up.
fn stop_session(
    registry: &BackgroundRegistry,
    id: &str,
    io: &crate::pty::session::SessionIo,
    on_output: &mut dyn FnMut(&str, &str),
) {
    use crate::pty::settle::WaitKind;
    #[cfg(unix)]
    use crate::pty::{session::WaitEnd, settle::Settle};
    let never = || false;
    registry.stopping(id);
    #[cfg(unix)]
    for (signal, grace) in [
        ("INT", KILL_GRACE / 2),
        ("TERM", KILL_GRACE / 2),
        ("HUP", HANGUP_GRACE),
    ] {
        registry.signal(id, signal);
        let end = io.wait(WaitKind::Stop, io.mark(), grace, &never, &never, on_output);
        if end == WaitEnd::Settled(Settle::Exited) {
            return;
        }
    }
    registry.kill(id);
    let _ = io.wait(
        WaitKind::Killed,
        io.mark(),
        SESSION_STOP_WAIT,
        &never,
        &never,
        on_output,
    );
}

/// How long a kill waits for the killed command's last output and exit.
const SESSION_STOP_WAIT: Duration = Duration::from_secs(3);

/// `bashlist` (`docs/tools/bash-tools.md`): every running session — its id, its
/// command, how long it has run, and whether it waits for input — so a model
/// that lost an id to a `/compact` or a `/resume` finds it without guessing.
fn run_list(background: Option<&BackgroundRegistry>) -> ToolOutcome {
    let running = background
        .map(|registry| {
            registry.look_again(None);
            registry.running()
        })
        .unwrap_or_default();
    ToolOutcome::ok(crate::pty::report::list(&running))
}

/// The model-facing error for a session id nothing answers to — naming the
/// ones that are running, so a model that lost track (after a `/compact`, a
/// `/resume`) can find its way back rather than guess.
///
/// A session the registry remembers ending (`ended`, with the calling
/// subagent — `None` for the lead) is said to have ended, and how: its final
/// output was already reported when the note was the caller's to read, or a
/// call of its own reported the exit; otherwise the session is another
/// conversation's, which its exit is reported to. "Already reported or never
/// existed" sent a model looking for an output it had never been shown
/// (`docs/tools/bash-tools.md` *One notice per exit*).
fn unknown_session_text(
    id: &str,
    running: &[(String, String)],
    ended: Option<(&crate::background::EndedSession, Option<&str>)>,
) -> String {
    // An id run together with more — a model's other arguments leaking into
    // the field — still holds the session it names: say so, rather than that
    // the session is gone (which a model believes, and starts over).
    let mut held = running.iter().filter(|(session, _)| {
        id.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == session)
    });
    if let (Some((session, command)), None) = (held.next(), held.next()) {
        return format!(
            "`session_id` takes the id alone, and {id:?} is not one. Session {session} \
             ({command}) is still running: call again with \"session_id\": \"{session}\"."
        );
    }
    let head = match ended {
        Some((ended, caller)) => {
            let outcome = crate::background::exit_outcome(ended.code, ended.stopper);
            if ended.reported_to(caller) {
                format!(
                    "Session {id} is no longer running — it {outcome}, and its final output \
                     was already reported."
                )
            } else {
                let reader = ended.reader.as_ref().map_or_else(
                    || "the main conversation".to_string(),
                    |agent| format!("agent {agent}"),
                );
                format!(
                    "Session {id} is no longer running — it {outcome}, so this call did \
                     nothing. It is not this conversation's session: its exit is reported to \
                     {reader}."
                )
            }
        }
        None => format!(
            "No running session {id} — it has exited (its final output was already reported) \
             or never existed."
        ),
    };
    if running.is_empty() {
        return format!("{head} No sessions are running.");
    }
    let list: Vec<String> = running
        .iter()
        .map(|(id, command)| format!("{id} ({command})"))
        .collect();
    format!("{head} Running sessions: {}.", list.join(", "))
}

/// How often a plain command's running cell is sent its output while it
/// flows — every line still arrives, batched; a burst of progress frames
/// costs one redraw per interval, not one per frame, each sampled between
/// two frames ([`crate::pty::pace`]).
const PIPE_STREAM_INTERVAL: Duration = Duration::from_millis(50);

/// A plain command's output as it arrives (`docs/tools/interactive-shell.md`):
/// folded the way a terminal would show it ([`Fold`] — a `\r`-redrawn
/// progress bar is one line in its final state, colour escapes gone), each
/// line kept once it ends — both ends of the output past the cap, the cut
/// marked ([`HeadTail`], `docs/tools/bash-tools.md`) — and streamed to the running
/// cell as [`ToolProgress::Screen`]: the ended lines appended, the line still
/// being drawn redrawn in place.
///
/// [`Fold`]: crate::pty::fold::Fold
/// [`HeadTail`]: crate::pty::fold::HeadTail
struct PipeOutput {
    fold: crate::pty::fold::Fold,
    /// What the model reads: the ended lines, both ends kept.
    kept: crate::pty::fold::HeadTail,
    /// Ended lines the running cell has not been sent yet.
    pending: String,
    /// Ended lines sent to the running cell so far, in bytes: past the cap
    /// only the line in progress keeps moving, as a session's stream does.
    streamed: usize,
    /// The line in progress as the running cell last showed it.
    shown: String,
    /// When the running cell is sent its next update — between two of the
    /// output's frames, never inside one.
    pace: crate::pty::pace::Pace,
    /// When output last arrived: what tells the pace a frame is whole.
    output_at: Option<Instant>,
    /// The bytes as they were read, within `cap` — what a Ctrl+B handoff
    /// replays, so the background shell folds the whole stream itself.
    raw: Vec<u8>,
    cap: usize,
}

impl PipeOutput {
    fn new(cap: usize) -> Self {
        Self {
            fold: crate::pty::fold::Fold::new(),
            kept: crate::pty::fold::HeadTail::new(),
            pending: String::new(),
            streamed: 0,
            shown: String::new(),
            pace: crate::pty::pace::Pace::new(PIPE_STREAM_INTERVAL),
            output_at: None,
            raw: Vec::new(),
            cap,
        }
    }

    /// Fold a chunk in, streaming the running cell (paced).
    fn absorb(&mut self, chunk: &[u8], on_output: &mut dyn FnMut(ToolProgress<'_>)) {
        let room = self.cap.saturating_sub(self.raw.len()).min(chunk.len());
        self.raw.extend_from_slice(&chunk[..room]);
        self.fold.feed(chunk);
        let lines = self.fold.take_settled();
        self.keep(&lines);
        self.output_at = Some(Instant::now());
        self.stream(on_output, false);
    }

    /// How long the poll loop may wait for the next chunk: no longer than
    /// an update held for the output to pause has left, so the update goes
    /// out in that pause.
    fn poll_interval(&self) -> Duration {
        self.pace
            .hold_left(Instant::now(), self.output_at)
            .map_or(BASH_POLL_INTERVAL, |left| {
                left.clamp(Duration::from_millis(1), BASH_POLL_INTERVAL)
            })
    }

    /// Keep ended lines: for the model, both ends; for the running cell,
    /// within the stream's cap.
    fn keep(&mut self, lines: &str) {
        self.kept.push(lines);
        let room = self.cap.saturating_sub(self.streamed + self.pending.len());
        let take = lines.floor_char_boundary(room);
        self.pending.push_str(&lines[..take]);
    }

    /// Send the running cell what changed since the last send — when the
    /// pace says an update is due ([`PIPE_STREAM_INTERVAL`], at a pause in
    /// the output), or always for the `last`.
    fn stream(&mut self, on_output: &mut dyn FnMut(ToolProgress<'_>), last: bool) {
        if !last && !self.pace.due(Instant::now(), self.output_at) {
            return;
        }
        let live = self.fold.current();
        if self.pending.is_empty() && live == self.shown {
            return;
        }
        on_output(ToolProgress::Screen {
            settled: &self.pending,
            live: &live,
        });
        self.streamed += self.pending.len();
        self.pending.clear();
        self.shown = live;
    }

    /// What a Ctrl+B handoff replays: the output as it was read.
    fn into_raw(self) -> Vec<u8> {
        self.raw
    }

    /// The command is done: the line still being drawn ends where it stands.
    /// Returns the output the model reads — both ends of it, the cut marked
    /// on a line of its own.
    fn finish(mut self, on_output: &mut dyn FnMut(ToolProgress<'_>)) -> String {
        let rest = std::mem::take(&mut self.fold).finish();
        self.keep(&rest);
        self.stream(on_output, true);
        self.kept.render(None)
    }
}

/// `read`: an image file (`tools::is_image_path`) is returned visually — see
/// [`read_image`]; a text file returns `cat -n`-style numbered lines,
/// byte-capped, read as a stream so that a window of a huge log costs the
/// window ([`tools::read_window`], `docs/performance/memory.md`). On a model whose
/// `/v1/models` record said "no image input" (`vision == Some(false)`), an
/// image read fails as a recoverable error before touching the file —
/// attaching would make the provider fail the whole turn instead
/// (`docs/tools/tools.md`).
fn run_read(arguments: &str, vision: Option<bool>, cancel: &CancelToken) -> ToolOutcome {
    let args: ReadArgs = match tools::parse_args(arguments) {
        Ok(a) => a,
        Err(e) => return arg_error(e),
    };
    if tools::is_image_path(&args.file_path) && vision == Some(false) {
        return ToolOutcome::error(format!(
            "cannot view {}: the current model does not support image input — \
             work with the file another way, or ask the user to switch to a \
             vision-capable model with /model",
            args.file_path
        ));
    }
    let path = Path::new(&args.file_path);
    let failed = |err: std::io::Error| {
        ToolOutcome::error(format!("could not read {}: {err}", args.file_path))
    };
    if tools::is_image_path(&args.file_path) {
        // A file too large to shrink is answered from its header, never read
        // whole: a disk image named `.png` is gigabytes.
        if let Ok(meta) = std::fs::metadata(path)
            && meta.is_file()
            && meta.len() > READ_IMAGE_WHOLE_MAX_BYTES
        {
            return read_large_image(&args.file_path, meta.len());
        }
        return match std::fs::read(path) {
            Ok(bytes) => read_image(&args.file_path, &bytes),
            Err(err) => failed(err),
        };
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) => return failed(err),
    };
    let reader = std::io::BufReader::new(Cancellable {
        inner: file,
        cancel,
    });
    match tools::read_window(reader, args.offset, args.limit, TOOL_OUTPUT_MAX_BYTES) {
        Ok(tools::ReadWindow::Empty) => {
            ToolOutcome::ok(format!("(file {} is empty)", args.file_path))
        }
        Ok(tools::ReadWindow::Text(output, truncated)) => {
            ToolOutcome::ok(output).with_truncated(truncated)
        }
        Err(err) => failed(err),
    }
}

/// A reader that gives way when the turn is cancelled: a `read` streams its
/// file, so a file with no end (`/dev/zero`) or a very slow one stops at
/// Esc instead of holding the turn's thread for good.
struct Cancellable<'a, R> {
    inner: R,
    cancel: &'a CancelToken,
}

impl<R: Read> Read for Cancellable<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(std::io::Error::other("the read was interrupted"));
        }
        self.inner.read(buf)
    }
}

/// The image branch of `read` (`docs/tools/tools.md`): bound the size, sniff the
/// real format from the bytes (the MIME must match the content, not the
/// extension, or a provider decodes garbage), read the header dimensions, and
/// return the facts as the text output with the base64 `data:` URL riding
/// [`ToolOutcome::image`] — the agent loop attaches it as a follow-up user
/// message. Every failure is a recoverable error the model reads.
fn read_image(path: &str, bytes: &[u8]) -> ToolOutcome {
    // Sniff the content (magic bytes), the clipboard module's pattern — an
    // io::Error is impossible over an in-memory cursor but handled anyway.
    let header = match image_header(path, std::io::Cursor::new(bytes)) {
        Ok(header) => header,
        Err(refusal) => return ToolOutcome::error(refusal),
    };
    // `/settings` **Auto-resize images**: a 12-megapixel photo is megabytes of
    // base64 the model reads no better than the same picture at 2000 pixels,
    // and past the byte cap it could not be sent at all. The *file* is
    // untouched — only what rides the request shrinks — so the fact line
    // leads with the file's own size and names the sent one after
    // (`docs/rendering/images.md`). Through the session's payload cache: a picture the
    // model reads twice is shrunk once.
    let sent =
        crate::images::downscale_for_model_at(std::path::Path::new(path), bytes, header.format);
    attach_image(path, &header, sent, bytes, bytes.len())
}

/// The most of an image file `read` reads whole. Past it the downscale
/// declines the bytes ([`crate::images::downscale_to`] — this is its source
/// cap, pinned by a test), so all the answer can hold is read off the file's
/// header and the session's payload cache ([`read_large_image`]).
const READ_IMAGE_WHOLE_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// [`read_image`] for a file past [`READ_IMAGE_WHOLE_MAX_BYTES`], answered
/// without reading it whole: its header says what it is and how big, and
/// what can be sent of it is a copy an earlier turn shrank, or nothing —
/// the answer [`read_image`] gives over the whole file's bytes.
fn read_large_image(path: &str, len: u64) -> ToolOutcome {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) => return ToolOutcome::error(format!("could not read {path}: {err}")),
    };
    let header = match large_image_header(path, std::io::BufReader::new(file)) {
        Ok(header) => header,
        Err(refusal) => return ToolOutcome::error(refusal),
    };
    let len = usize::try_from(len).unwrap_or(usize::MAX);
    match crate::images::cached_downscale(std::path::Path::new(path), header.format) {
        Some(small) => attach_image(path, &header, Some(small), &[], len),
        None => image_too_large(path, len),
    }
}

/// What a picture's header says: what it is, and its size in pixels.
struct ImageHeader {
    /// The sniffed format, kept for a decoder: the auto-resize needs one.
    format: image::ImageFormat,
    mime: &'static str,
    label: &'static str,
    width: u32,
    height: u32,
}

/// Sniff and size the picture `source` holds — the MIME must match the
/// content, not the extension, or a provider decodes garbage — or the
/// recoverable error the model reads.
fn image_header(
    path: &str,
    source: impl std::io::BufRead + std::io::Seek,
) -> Result<ImageHeader, String> {
    let (reader, kind) = sniff_image(path, source)?;
    let size = reader.into_dimensions();
    sized_header(path, kind, size.map_err(|err| err.to_string()))
}

/// [`image_header`] for a file past [`READ_IMAGE_WHOLE_MAX_BYTES`]. A JPEG
/// is sized off its frame header ([`crate::images::jpeg::frame_size`]):
/// the image decoder reads the whole file before it parses one, and this
/// file is too large for that to buy anything.
fn large_image_header(
    path: &str,
    source: impl std::io::BufRead + std::io::Seek,
) -> Result<ImageHeader, String> {
    let (reader, kind) = sniff_image(path, source)?;
    let size = if kind.0 == image::ImageFormat::Jpeg {
        match crate::images::jpeg::frame_size(reader.into_inner()) {
            Ok(Some(size)) => Ok(size),
            Ok(None) => Err("it has no frame header the decoder reads".to_string()),
            Err(err) => Err(err.to_string()),
        }
    } else {
        reader.into_dimensions().map_err(|err| err.to_string())
    };
    sized_header(path, kind, size)
}

/// A sniffed picture's format, MIME type and label ([`vision_format`]).
type ImageKind = (image::ImageFormat, &'static str, &'static str);

/// The picture `source` holds, sniffed — the MIME must match the content,
/// not the extension — with its reader back at the start.
fn sniff_image<R: std::io::BufRead + std::io::Seek>(
    path: &str,
    source: R,
) -> Result<(image::ImageReader<R>, ImageKind), String> {
    let reader = image::ImageReader::new(source)
        .with_guessed_format()
        .map_err(|err| format!("could not inspect {path}: {err}"))?;
    let kind = reader
        .format()
        .and_then(|format| vision_format(format).map(|(mime, label)| (format, mime, label)));
    match kind {
        Some(kind) => Ok((reader, kind)),
        None => Err(format!(
            "{path} is not a supported image (its content is not png/jpeg/gif/webp) — \
             read it as text or convert it first"
        )),
    }
}

/// The header of a `kind` picture whose size reading gave `size`.
fn sized_header(
    path: &str,
    (format, mime, label): ImageKind,
    size: Result<(u32, u32), String>,
) -> Result<ImageHeader, String> {
    let (width, height) =
        size.map_err(|err| format!("could not decode {path} as an image: {err}"))?;
    Ok(ImageHeader {
        format,
        mime,
        label,
        width,
        height,
    })
}

/// The refusal of a picture past the attachment cap, `size` bytes to send.
fn image_too_large(path: &str, size: usize) -> ToolOutcome {
    const MB: f64 = 1024.0 * 1024.0;
    ToolOutcome::error(format!(
        "image {path} is too large to attach ({:.1} MB; the limit is {:.2} MB) — \
         turn on Auto-resize images in /settings, or downscale it with a bash command first",
        size as f64 / MB,
        tools::READ_IMAGE_MAX_BYTES as f64 / MB,
    ))
}

/// Attach the picture at `path`: `sent`, the copy shrunk for the model, or
/// when there is none the file's own `bytes` — `file_len` of them — and
/// answer with the facts line.
fn attach_image(
    path: &str,
    header: &ImageHeader,
    sent: Option<crate::images::Downscaled>,
    bytes: &[u8],
    file_len: usize,
) -> ToolOutcome {
    let (width, height) = (header.width, header.height);
    let (payload, mime, label) = match &sent {
        Some(small) => {
            let (mime, label) = vision_format(small.format).unwrap_or((header.mime, header.label));
            (small.bytes.as_slice(), mime, label)
        }
        None => (bytes, header.mime, header.label),
    };
    if payload.len() > tools::READ_IMAGE_MAX_BYTES {
        return image_too_large(path, payload.len());
    }
    // The session keeps this one encoding: every later turn re-sends the
    // picture, and reads it back from the cache rather than from the file
    // (`docs/performance/memory.md`).
    let url = crate::images::remember_attachment(std::path::Path::new(path), payload, mime);
    // The cell this read resolves draws the picture from the file, so the
    // renderer hears that it is there — over a verdict that it was gone: a
    // resumed conversation that found this path missing, its `/tmp`
    // screenshot wiped by a reboot, before the agent took it again
    // (`docs/rendering/images.md`, *A picture whose file is gone*).
    crate::images::remember_size(path, (width, height));
    let text = match &sent {
        Some(small) => tools::format_read_image_resized(
            label,
            width,
            height,
            file_len,
            small.size,
            small.bytes.len(),
        ),
        None => tools::format_read_image(label, width, height, file_len),
    };
    ToolOutcome::ok(text).with_image(url)
}

/// The `(MIME, display label)` for a sniffed format — `None` for anything a
/// vision-capable OpenAI-compatible endpoint doesn't accept.
fn vision_format(format: image::ImageFormat) -> Option<(&'static str, &'static str)> {
    match format {
        image::ImageFormat::Png => Some(("image/png", "PNG")),
        image::ImageFormat::Jpeg => Some(("image/jpeg", "JPEG")),
        image::ImageFormat::Gif => Some(("image/gif", "GIF")),
        image::ImageFormat::WebP => Some(("image/webp", "WebP")),
        _ => None,
    }
}

/// `write`: create parent dirs and write the file, reporting a diff vs the old
/// contents (or a `Wrote …` summary for a new file).
fn run_write(arguments: &str) -> ToolOutcome {
    let args: WriteArgs = match tools::parse_args(arguments) {
        Ok(a) => a,
        Err(e) => return arg_error(e),
    };
    let path = Path::new(&args.file_path);
    let existed = path.exists();
    let old = if existed {
        std::fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    if let Err(err) = create_parents(path) {
        return ToolOutcome::error(format!("could not create parent directories: {err}"));
    }
    if let Err(err) = std::fs::write(path, &args.content) {
        return ToolOutcome::error(format!("could not write {}: {err}", args.file_path));
    }
    let display = describe_change(&args.file_path, &old, &args.content, !existed);
    // The cell keeps the numbered body; the model reads one line, because the
    // content it just sent replays verbatim on the call itself
    // (`docs/tools/tools.md`, `docs/context/context.md`). A write that changed nothing has
    // no body to spare it, so it stays single-text.
    if old == args.content {
        return ToolOutcome::ok(display);
    }
    ToolOutcome::ok(display).with_context(tools::write_ack(&args.file_path, !existed))
}

/// `edit`: exact-string replacement (the pure [`tools::apply_edit`]), written
/// back to disk, reported as a diff.
fn run_edit(arguments: &str) -> ToolOutcome {
    let args: EditArgs = match tools::parse_args(arguments) {
        Ok(a) => a,
        Err(e) => return arg_error(e),
    };
    let path = Path::new(&args.file_path);
    let old = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(err) => return ToolOutcome::error(format!("could not read {}: {err}", args.file_path)),
    };
    let result = match tools::apply_edit(&old, &args.old_string, &args.new_string, args.replace_all)
    {
        Ok(r) => r,
        Err(e) => return ToolOutcome::error(e.to_string()),
    };
    if let Err(err) = std::fs::write(path, &result.new_content) {
        return ToolOutcome::error(format!("could not write {}: {err}", args.file_path));
    }
    // [`run_write`]'s split: the diff hunks are the cell, the ack is the
    // conversation. `apply_edit` refuses a no-op, so there is always a change.
    ToolOutcome::ok(describe_change(
        &args.file_path,
        &old,
        &result.new_content,
        false,
    ))
    .with_context(tools::edit_ack(&args.file_path, result.replacements))
}

/// The model-facing result of a `write`/`edit` — also exactly what the cell
/// shows (the TUI restyles the rows; see `docs/tools/tools.md`). A brand-new file is
/// a `Wrote {N} lines to {path}` head over the numbered contents
/// ([`tools::write_report`]); a change to existing content is an
/// `Updated {path} (+A -D)` head over the numbered diff hunks
/// ([`tools::update_report`]). The numbers match the `read` tool's, so the
/// model can cite them in a follow-up `edit`; the head's path is the compact
/// cwd-relative display form ([`tools::display_path`] — `../` climbs for a
/// target outside the cwd), while the cell header keeps the model's own
/// argument verbatim.
fn describe_change(path: &str, old: &str, new: &str, created: bool) -> String {
    let shown = shown_path(path);
    if created {
        tools::write_report(&shown, new)
    } else {
        tools::update_report(&shown, old, new)
    }
}

/// The display form of a tool path — [`tools::display_path`] against the
/// process cwd (the same directory every relative tool path resolves in), the
/// path unchanged when the cwd is unreadable.
fn shown_path(path: &str) -> String {
    match std::env::current_dir() {
        Ok(cwd) => tools::display_path(path, &cwd),
        Err(_) => path.to_string(),
    }
}

/// Create the parent directories of `path`, if any (a bare filename has none).
fn create_parents(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => std::fs::create_dir_all(parent),
        _ => Ok(()),
    }
}

/// A unique temp path under the system temp dir for a test file.
#[cfg(test)]
fn temp_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("alter-zero-exec-test-{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_read_with_no_end_gives_way_to_a_cancel() {
        // A streamed read of a file that never ends holds bounded memory, so
        // it is the cancel that must end it (`docs/performance/memory.md`).
        let cancel = CancelToken::new();
        let reading = cancel.clone();
        let reader =
            std::thread::spawn(move || run_read(r#"{"file_path":"/dev/zero"}"#, None, &reading));
        std::thread::sleep(Duration::from_millis(100));
        cancel.cancel();
        let outcome = reader.join().expect("the read returns");
        assert!(!outcome.ok);
        assert_eq!(
            outcome.output,
            "could not read /dev/zero: the read was interrupted"
        );
    }

    fn call(name: &str, args: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "c".to_string(),
            name: name.to_string(),
            arguments: args.to_string(),
        }
    }

    fn exec(name: &str, args: &str) -> ToolOutcome {
        RealToolExecutor::new().execute(&call(name, args), &CancelToken::new(), &mut |_| {})
    }

    #[test]
    fn an_imagegen_call_with_no_setup_is_declined_recoverably() {
        // A model can name a tool it was never offered (docs/tools/imagegen.md).
        let outcome = exec(
            crate::llm::imagegen::IMAGEGEN_TOOL_NAME,
            r#"{"prompt": "a fox"}"#,
        );
        assert!(!outcome.ok);
        assert!(outcome.output.contains("/login"), "{}", outcome.output);
    }

    #[test]
    fn an_imagegen_call_reaches_the_tool_when_a_setup_is_attached() {
        let setup = crate::llm::imagegen::ImagegenSetup {
            signin: crate::llm::imagegen::ChatGptSignin::default(),
            dir: std::path::PathBuf::from("/nowhere"),
            skill: None,
            model: crate::llm::imagegen::IMAGE_MODEL.to_string(),
        };
        let outcome = RealToolExecutor::new().with_imagegen(Some(setup)).execute(
            &call(
                crate::llm::imagegen::IMAGEGEN_TOOL_NAME,
                r#"{"prompt": "a fox"}"#,
            ),
            &CancelToken::new(),
            &mut |_| {},
        );
        // The tool itself answered: nobody is signed in.
        assert!(!outcome.ok);
        assert_eq!(outcome.output, crate::llm::auth::NOT_SIGNED_IN);
    }

    #[test]
    fn an_imagegen_call_counts_the_conversation_images_the_executor_holds() {
        let setup = crate::llm::imagegen::ImagegenSetup {
            signin: crate::llm::imagegen::ChatGptSignin::default(),
            dir: std::path::PathBuf::from("/nowhere"),
            skill: None,
            model: crate::llm::imagegen::IMAGE_MODEL.to_string(),
        };
        let images = crate::llm::imagegen::ConversationImages::default();
        let executor = RealToolExecutor::new()
            .with_imagegen(Some(setup))
            .with_conversation_images(images.clone());
        let run = || {
            executor.execute(
                &call(
                    crate::llm::imagegen::IMAGEGEN_TOOL_NAME,
                    r#"{"prompt": "add a hat", "num_last_images_to_include": 1}"#,
                ),
                &CancelToken::new(),
                &mut |_| {},
            )
        };
        // Nothing recorded yet: there is no newest image to take.
        assert_eq!(
            run().output,
            "requested the last 1 conversation images, but only 0 were available"
        );
        // The round records what it sends, and the call sees it at once.
        images.record(&[crate::llm::ChatMessage::with_parts(
            "user",
            vec![crate::llm::ContentPart::image("data:image/png;base64,Zm9v")],
        )]);
        assert_eq!(run().output, crate::llm::auth::NOT_SIGNED_IN);
    }

    /// A running cell as the TUI keeps it: a `ToolScreen`'s settled text
    /// appended and its live rows replacing the last ones
    /// (`App::push_tool_screen`), every state it passed through kept as a
    /// frame.
    #[cfg(unix)]
    #[derive(Default)]
    struct LiveCell {
        view: String,
        live_len: usize,
        frames: Vec<String>,
    }

    #[cfg(unix)]
    impl LiveCell {
        fn take(&mut self, progress: ToolProgress<'_>) {
            match progress {
                ToolProgress::Screen { settled, live } => {
                    self.live_len =
                        crate::app::apply_tool_screen(&mut self.view, self.live_len, settled, live);
                }
                ToolProgress::Title(_) => return,
            }
            self.frames.push(self.view.clone());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_plain_commands_progress_bar_reaches_the_model_once() {
        // curl's meter, tqdm, ffmpeg: `\r` frames on a pipe. The model reads
        // the line as a terminal would show it — its final frame — and the
        // running cell redraws it in place (docs/tools/interactive-shell.md).
        let command = r"printf 'fetching\n'; for p in 10 40 70 100; do printf '\r%3d%%' $p; sleep 0.15; done; printf '\n'";
        let mut cell = LiveCell::default();
        let out = RealToolExecutor::new().execute(
            &call(
                "bash",
                &serde_json::json!({ "command": command }).to_string(),
            ),
            &CancelToken::new(),
            &mut |progress| cell.take(progress),
        );
        assert_eq!(out.output, "Exit code: 0\nfetching\n100%\n");
        assert!(
            cell.frames.iter().any(|frame| frame == "fetching\n 40%"),
            "the bar streamed as it moved: {:?}",
            cell.frames
        );
        assert!(
            cell.frames
                .iter()
                .all(|frame| frame.matches('%').count() <= 1),
            "one row per bar: {:?}",
            cell.frames
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_plain_commands_redraw_written_in_pieces_never_reaches_the_cell_half_drawn() {
        // A spinner on a pipe, npm's way: each frame a column move and an
        // erase, then the glyph, written apart. Sampled as the erase landed
        // — the read that made the update due — the cell showed the blanked
        // line instead of the spinner, frame after frame; it is sampled in
        // the pause between frames instead (`pty::pace`).
        //
        // The pieces are a millisecond apart, spent running rather than
        // asleep: a sleep ends when the scheduler gets back to it, which on
        // a loaded runner — macOS's three cores under the whole suite —
        // came past the pacer's settle often enough to split a frame there
        // every run. Woken by the sleep between frames, the program draws
        // a whole frame in one slice, and a millisecond is still far longer
        // than a read, so the pieces still arrive apart.
        let python = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("python3").is_file())
        });
        if !python {
            eprintln!("skipped: no python3");
            return;
        }
        let command = r#"python3 -c 'import os, time
os.write(1, b"installing\n")
for glyph in "abcdefghijkl":
    os.write(1, b"\x1b[1G\x1b[0K")
    apart = time.perf_counter() + 0.001
    while time.perf_counter() < apart:
        pass
    os.write(1, glyph.encode())
    time.sleep(0.06)
os.write(1, b"\n")'"#;
        let mut cell = LiveCell::default();
        let out = RealToolExecutor::new().execute(
            &call(
                "bash",
                &serde_json::json!({ "command": command }).to_string(),
            ),
            &CancelToken::new(),
            &mut |progress| cell.take(progress),
        );
        assert_eq!(out.output, "Exit code: 0\ninstalling\nl\n");
        // Every view but the settled last one: the spinner's line turning.
        let turning: Vec<&String> = cell
            .frames
            .iter()
            .filter(|frame| frame.as_str() != "installing\nl\n")
            .collect();
        assert!(
            turning.len() >= 5,
            "it streamed as the spinner turned: {:?}",
            cell.frames
        );
        assert!(
            turning.iter().all(|frame| frame
                .strip_prefix("installing\n")
                .is_some_and(|glyph| glyph.chars().count() == 1)),
            "a frame reached the cell half drawn: {:?}",
            cell.frames
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_plain_commands_escapes_never_reach_the_model_but_its_tabs_do() {
        let command = r"printf '\033[1;31merror\033[0m: bad\n\tindented  \n'";
        let out = exec(
            "bash",
            &serde_json::json!({ "command": command }).to_string(),
        );
        assert_eq!(out.output, "Exit code: 0\nerror: bad\n\tindented  \n");
    }

    #[cfg(unix)]
    #[test]
    fn a_plain_commands_long_output_keeps_both_ends_and_says_so() {
        // The head alone lost a build's summary, and it stopped mid-line
        // without a word to the model (docs/tools/bash-tools.md).
        let out = exec("bash", r#"{"command":"seq 1 30000"}"#);
        assert!(out.ok, "{}", &out.output[..200]);
        assert!(out.output.starts_with("Exit code: 0\n1\n2\n3\n"));
        assert!(
            out.output.contains(" lines omitted]\n"),
            "the cut is marked: {}",
            &out.output[out.output.len() / 4..out.output.len() / 4 + 200]
        );
        assert!(out.output.ends_with("\n29999\n30000\n"));
        assert!(
            !out.truncated,
            "the marker is in the text, not a trailing `…`"
        );
    }

    /// One line longer than all the model is given, then another.
    #[cfg(unix)]
    const LONG_LINE: &str = "seq 1 40000 | tr '\\n' ,; echo; echo after";

    /// What [`LONG_LINE`] prints.
    #[cfg(unix)]
    fn long_line() -> String {
        let line: String = (1..=40_000).map(|n| format!("{n},")).collect();
        line + "\nafter\n"
    }

    #[cfg(unix)]
    #[test]
    fn a_plain_commands_long_line_keeps_both_ends_and_says_so() {
        // A one-line JSON file, a minified bundle: past the cap its end was
        // dropped without a word, and a short line after it left nothing of
        // the line at all (docs/tools/bash-tools.md).
        let mut cell = LiveCell::default();
        let out = RealToolExecutor::new().execute(
            &call(
                "bash",
                &serde_json::json!({ "command": LONG_LINE }).to_string(),
            ),
            &CancelToken::new(),
            &mut |progress| cell.take(progress),
        );
        assert!(out.output.starts_with("Exit code: 0\n1,2,3,"));
        let (start, end) = out
            .output
            .split_once(" characters omitted]\n")
            .expect("the cut is marked");
        assert!(end.ends_with(",39999,40000,\nafter\n"));
        let (start, omitted) = start.rsplit_once("\n[… ").expect("the mark opens");
        let start = start.strip_prefix("Exit code: 0\n").expect("the frame");
        let whole = long_line();
        assert!(whole.starts_with(start) && whole.ends_with(end));
        assert_eq!(
            start.len() + omitted.parse::<usize>().expect("a count") + end.len(),
            whole.len()
        );
        assert!(
            whole.starts_with(&cell.view),
            "the running cell showed the line as one line"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bash_streams_its_output_to_the_sink() {
        // The live-output sink receives the command's output as it runs; by the
        // time execute returns it has seen all of it, and the framed final still
        // carries the same body (docs/tools/tool-streaming.md).
        let mut cell = LiveCell::default();
        let out = RealToolExecutor::new().execute(
            &call("bash", r#"{"command":"printf 'a\nb\nc\n'"}"#),
            &CancelToken::new(),
            &mut |progress| cell.take(progress),
        );
        assert!(out.ok, "got {}", out.output);
        assert_eq!(
            cell.view, "a\nb\nc\n",
            "the sink tails the full output as complete lines"
        );
        assert!(
            out.output.contains("a\nb\nc"),
            "the framed final still carries the body: {}",
            out.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn bash_streams_a_trailing_line_without_a_newline() {
        // A final line with no trailing '\n' is still flushed to the sink once,
        // at the end (before the ToolEnd overwrite), so the sink sees everything.
        let mut cell = LiveCell::default();
        let out = RealToolExecutor::new().execute(
            &call("bash", r#"{"command":"printf 'x\ny'"}"#),
            &CancelToken::new(),
            &mut |progress| cell.take(progress),
        );
        assert!(out.ok, "got {}", out.output);
        assert_eq!(
            cell.view, "x\ny",
            "the partial trailing line is flushed too"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bash_survives_a_stale_detach_helper() {
        // The helper is a fallback TIER (`subprocess::tiers`), not the only
        // route: with the `setsid` binary present the chain never needs it,
        // and even a helper path that no longer exists (the TUI binary
        // replaced or deleted mid-session) must not break the tool — the
        // chain lands on a working tier either way. The real helper's conduct
        // (setsid → no controlling terminal, then exec `sh -c`) is covered by
        // tests/detached_exec.rs against the built binary, and by smoke.
        let out = RealToolExecutor::new()
            .with_detach_helper(Some(temp_path("no-such-helper")))
            .execute(
                &call("bash", r#"{"command":"echo hi"}"#),
                &CancelToken::new(),
                &mut |_| {},
            );
        assert!(out.ok, "the chain survives a stale helper: {}", out.output);
        assert!(out.output.contains("hi"), "got {}", out.output);
    }

    #[cfg(unix)]
    #[test]
    fn bash_runs_a_command_and_frames_the_exit_code() {
        let out = exec("bash", r#"{"command":"echo hello"}"#);
        assert!(out.ok);
        assert!(out.output.starts_with("Exit code: 0"), "got {}", out.output);
        assert!(out.output.contains("hello"));
        // …and as data, for the rollout (docs/sessions/rollout-records.md).
        assert_eq!(out.exit_code, Some(0));
    }

    #[cfg(unix)]
    #[test]
    fn bash_reports_a_nonzero_exit_as_a_failure() {
        let out = exec("bash", r#"{"command":"exit 3"}"#);
        assert!(!out.ok);
        assert!(out.output.contains("Exit code: 3"));
        assert_eq!(out.exit_code, Some(3));
        // An ordinary failure: the loop's default kind covers it.
        assert_eq!(out.error_kind, None);
    }

    #[cfg(unix)]
    #[test]
    fn bash_merges_stderr_into_the_output() {
        let out = exec("bash", r#"{"command":"echo oops 1>&2"}"#);
        assert!(out.output.contains("oops"));
    }

    #[cfg(unix)]
    #[test]
    fn bash_times_out_a_slow_command() {
        // The live schema spelling — the sibling tests below keep the
        // `timeout_ms` alias covered.
        let out = exec("bash", r#"{"command":"sleep 5","timeout":150}"#);
        assert!(!out.ok);
        assert!(out.output.contains("timed out"), "got {}", out.output);
        // Stopped, not exited: the reason without an exit code.
        assert_eq!(out.error_kind, Some(crate::stream::ToolErrorKind::TimedOut));
        assert_eq!(out.exit_code, None);
    }

    #[cfg(unix)]
    #[test]
    fn bash_does_not_hang_on_a_backgrounded_grandchild() {
        // `sleep 10 &` makes `sh` fork `sleep` into the background and exit 0 at
        // once. `sleep` inherits the stdout/stderr pipe, so read_capped never
        // sees EOF — joining the reader would block ~10s (the timeout defeated).
        // Killing the whole process group reaps the straggler, so the call
        // returns promptly. Assert it finishes well under the 10s straggler.
        let start = std::time::Instant::now();
        let out = exec("bash", r#"{"command":"sleep 10 &","timeout_ms":30000}"#);
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "run_bash returned in {elapsed:?} — a backgrounded grandchild made it hang"
        );
        assert!(out.ok, "the command itself exits 0");
    }

    #[cfg(unix)]
    #[test]
    fn bash_timeout_is_honoured_even_when_a_child_survives() {
        // A foreground long child that `sh` forked (not exec'd): on timeout,
        // killing `sh` alone would orphan the child holding the pipe and the
        // join would wait it out. The group kill must make the timeout prompt.
        let start = std::time::Instant::now();
        let out = exec(
            "bash",
            r#"{"command":"(sleep 10 & wait)","timeout_ms":300}"#,
        );
        let elapsed = start.elapsed();
        assert!(!out.ok);
        assert!(out.output.contains("timed out"), "got {}", out.output);
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "the timeout took {elapsed:?} — a surviving child defeated it"
        );
    }

    #[test]
    fn read_returns_numbered_lines() {
        let path = temp_path("read.txt");
        std::fs::write(&path, "alpha\nbeta\n").unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(out.ok);
        assert!(out.output.contains("1 alpha"), "got {}", out.output);
        assert!(out.output.contains("2 beta"));
    }

    // ===== image reads (docs/tools/tools.md) =====

    #[test]
    fn read_of_a_png_attaches_the_image() {
        let path = temp_path("read-image.png");
        image::RgbaImage::from_pixel(3, 2, image::Rgba([220, 20, 20, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(out.ok, "got {}", out.output);
        assert!(
            out.output.starts_with("Read image "),
            "the marker head leads: {}",
            out.output
        );
        assert!(out.output.contains("PNG"), "sniffed format: {}", out.output);
        assert!(out.output.contains("3x2"), "dimensions: {}", out.output);
        // Concise, Claude-Code style: one fact line, the path left to the
        // `● Read({path})` header and the follow-up `[image]` note.
        assert_eq!(
            out.output.lines().count(),
            1,
            "one concise line: {}",
            out.output
        );
        assert!(
            !out.output.contains(&path.display().to_string()),
            "the path never repeats in the fact line: {}",
            out.output
        );
        let url = out.image.expect("the data: URL rides beside the text");
        assert!(url.starts_with("data:image/png;base64,"), "got {url}");
        assert!(
            !out.output.contains("base64"),
            "the URL never pollutes the text output: {}",
            out.output
        );
    }

    #[test]
    fn an_image_read_tells_the_renderer_its_picture_is_there() {
        // A resumed conversation can have found this very path missing — a
        // screenshot under `/tmp`, wiped by a reboot — and the agent taking
        // it again and reading it must draw again rather than inherit the
        // old verdict (`docs/rendering/images.md`, *A picture whose file is gone*).
        let path = temp_path("read-image-seen-again.png");
        let name = path.to_str().unwrap().to_string();
        crate::images::remember_missing(&name);
        image::RgbaImage::from_pixel(3, 2, image::Rgba([220, 20, 20, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let out = exec("read", &serde_json::json!({"file_path": name}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(out.ok, "got {}", out.output);
        assert!(
            !crate::images::known_missing(&name),
            "the read saw the picture"
        );
        assert_eq!(crate::images::known_size(&name), Some((3, 2)));
    }

    #[test]
    fn read_image_mime_follows_the_sniffed_content_not_the_extension() {
        // JPEG bytes misnamed .png: the data: URL must say image/jpeg or a
        // provider decodes garbage.
        let path = temp_path("read-image-mislabeled.png");
        image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3]))
            .save_with_format(&path, image::ImageFormat::Jpeg)
            .unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(out.ok, "got {}", out.output);
        assert!(out.output.contains("JPEG"), "got {}", out.output);
        let url = out.image.expect("attached");
        assert!(url.starts_with("data:image/jpeg;base64,"), "got {url}");
    }

    #[test]
    fn read_of_a_misnamed_non_image_is_a_recoverable_error() {
        let path = temp_path("read-not-an-image.png");
        std::fs::write(&path, "just text pretending to be pixels").unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(!out.ok, "got {}", out.output);
        assert!(out.image.is_none());
        assert!(
            out.output.contains("not"),
            "the model learns the file isn't an image: {}",
            out.output
        );
    }

    #[test]
    fn an_oversized_file_that_is_not_an_image_says_exactly_that() {
        // Megabytes of zeroes named `.png`. The sniff runs before the size
        // check now — auto-resize can rescue an oversized *picture*, so
        // "too large" would be the wrong first answer — and what this file
        // actually is is not a picture at all.
        let path = temp_path("read-image-huge.png");
        std::fs::write(&path, vec![0u8; tools::READ_IMAGE_MAX_BYTES + 1]).unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(!out.ok, "got {}", out.output);
        assert!(out.image.is_none());
        assert!(
            out.output.contains("not a supported image"),
            "the model learns what is actually wrong: {}",
            out.output
        );
    }

    #[test]
    fn the_downscale_declines_an_image_past_what_read_reads_whole() {
        // An image past `READ_IMAGE_WHOLE_MAX_BYTES` is answered from its
        // header, which is what a read of the whole file answered only while
        // the downscale declines a source that large. A picture that needs
        // shrinking, and that bytes after it do not keep from decoding, is
        // shrunk short of the size and declined past it.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(2400, 2400, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        })
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
        let mut bytes = png.into_inner();
        let cap = crate::images::AUTO_RESIZE_MAX_PIXELS;
        bytes.resize(bytes.len() + (1 << 20), 0);
        assert!(
            crate::images::downscale_to(&bytes, image::ImageFormat::Png, cap).is_some(),
            "shrunk short of the size"
        );
        bytes.resize(usize::try_from(READ_IMAGE_WHOLE_MAX_BYTES).unwrap() + 1, 0);
        assert!(
            crate::images::downscale_to(&bytes, image::ImageFormat::Png, cap).is_none(),
            "declined past it"
        );
    }

    #[test]
    fn an_image_past_the_resize_cap_is_downscaled_not_refused() {
        // `/settings` **Auto-resize images**, on by default: the file keeps
        // its own size (which is what the cell draws), and the fact line names
        // the original first and what was uploaded after (`docs/rendering/images.md`).
        let path = temp_path("read-image-big.png");
        image::RgbImage::from_pixel(3000, 2000, image::Rgb([10, 120, 220]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(out.ok, "got {}", out.output);
        assert!(
            out.output.starts_with("Read image (PNG, 3000x2000,"),
            "the file's own facts lead: {}",
            out.output
        );
        assert!(
            out.output.contains("sent resized to 2000x1333"),
            "and the uploaded size is named: {}",
            out.output
        );
        assert_eq!(
            crate::images::read_image_size(&out.output),
            Some((3000, 2000)),
            "the renderer still reads the size of the file it will draw"
        );
        assert!(out.image.is_some(), "the pixels still ride along");
    }

    #[test]
    fn an_image_read_on_a_known_non_vision_model_is_a_recoverable_error() {
        // The model's /v1/models record said "no image input": attaching
        // anyway would make the provider fail the whole turn (OpenRouter
        // 404s "No endpoints found that support image input"), so the read
        // resolves as an error the model reads and can act on instead.
        let path = temp_path("read-image-no-vision.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let out = RealToolExecutor::new().with_vision(Some(false)).execute(
            &call("read", &serde_json::json!({"file_path": path}).to_string()),
            &CancelToken::new(),
            &mut |_| {},
        );
        std::fs::remove_file(&path).ok();
        assert!(!out.ok, "got {}", out.output);
        assert!(out.image.is_none(), "nothing is attached");
        assert!(
            out.output.contains("does not support image input"),
            "the model learns why: {}",
            out.output
        );
        assert!(
            out.output.contains("/model"),
            "and how the user could fix it: {}",
            out.output
        );
    }

    #[test]
    fn vision_true_or_unknown_still_attaches_and_text_reads_ignore_the_gate() {
        let path = temp_path("read-image-vision-ok.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 9, 9, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        for vision in [Some(true), None] {
            let out = RealToolExecutor::new().with_vision(vision).execute(
                &call("read", &serde_json::json!({"file_path": path}).to_string()),
                &CancelToken::new(),
                &mut |_| {},
            );
            assert!(out.ok, "vision {vision:?}: {}", out.output);
            assert!(out.image.is_some(), "vision {vision:?} attaches");
        }
        std::fs::remove_file(&path).ok();
        // The gate never touches a text read.
        let text = temp_path("read-text-no-vision.txt");
        std::fs::write(&text, "alpha\n").unwrap();
        let out = RealToolExecutor::new().with_vision(Some(false)).execute(
            &call("read", &serde_json::json!({"file_path": text}).to_string()),
            &CancelToken::new(),
            &mut |_| {},
        );
        std::fs::remove_file(&text).ok();
        assert!(out.ok, "got {}", out.output);
        assert!(out.output.contains("1 alpha"));
    }

    #[test]
    fn a_text_read_carries_no_image() {
        let path = temp_path("read-plain.txt");
        std::fs::write(&path, "alpha\n").unwrap();
        let out = exec("read", &serde_json::json!({"file_path": path}).to_string());
        std::fs::remove_file(&path).ok();
        assert!(out.ok);
        assert!(out.image.is_none(), "text reads stay text-only");
    }

    #[test]
    fn read_of_a_missing_file_is_a_recoverable_error() {
        let out = exec("read", r#"{"file_path":"/definitely/not/here.txt"}"#);
        assert!(!out.ok);
        assert!(out.output.contains("could not read"));
    }

    /// The head's expected display path — the same cwd-relative form
    /// `describe_change` derives, computed against the test process's cwd so
    /// the assertion holds wherever the temp dir lives.
    fn shown(path: &Path) -> String {
        tools::display_path(
            &path.display().to_string(),
            &std::env::current_dir().unwrap(),
        )
    }

    #[test]
    fn write_creates_a_new_file_and_reports_it() {
        let path = temp_path("write-new.txt");
        std::fs::remove_file(&path).ok();
        let out = exec(
            "write",
            &serde_json::json!({"file_path": path, "content": "one\ntwo\n"}).to_string(),
        );
        let written = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(out.ok);
        assert_eq!(written, "one\ntwo\n");
        // Check the executor uses the display formatter. Its own tests pin
        // the relative form; the checkout and temp file can be on different
        // drives on Windows, where the formatter keeps the absolute path.
        assert_eq!(
            out.output.lines().next(),
            Some(format!("Wrote 2 lines to {}", shown(&path)).as_str()),
            "got {}",
            out.output
        );
        // The body echoes the new file as numbered lines (the TUI's preview
        // and the model's reference for follow-up edits).
        assert!(out.output.contains("1 one"), "got {}", out.output);
        assert!(out.output.contains("2 two"));
    }

    #[test]
    fn write_over_existing_content_shows_a_diff() {
        let path = temp_path("write-over.txt");
        std::fs::write(&path, "keep\nold\n").unwrap();
        let out = exec(
            "write",
            &serde_json::json!({"file_path": path, "content": "keep\nnew\n"}).to_string(),
        );
        std::fs::remove_file(&path).ok();
        assert!(out.ok);
        assert_eq!(
            out.output.lines().next(),
            Some(format!("Updated {} (+1 -1)", shown(&path)).as_str()),
            "got {}",
            out.output
        );
        // The diff body carries line numbers (codex's numbered hunks).
        assert!(out.output.contains("2 -old"), "got {}", out.output);
        assert!(out.output.contains("2 +new"));
    }

    #[test]
    fn edit_replaces_and_writes_back() {
        let path = temp_path("edit.txt");
        std::fs::write(&path, "let x = 1;\nlet y = 2;\n").unwrap();
        let out = exec(
            "edit",
            &serde_json::json!({"file_path": path, "old_string": "let x = 1;", "new_string": "let x = 42;"}).to_string(),
        );
        let after = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(out.ok);
        assert_eq!(after, "let x = 42;\nlet y = 2;\n");
        assert!(out.output.contains("1 +let x = 42;"), "got {}", out.output);
    }

    #[test]
    fn write_hands_the_model_one_line_and_the_cell_the_numbered_body() {
        // The two-text split (`ToolOutcome::context`, docs/tools/tools.md): the
        // numbered content is the *cell*, and what rides the conversation is
        // one line — the arguments already carry the content verbatim.
        let path = temp_path("write-ack-new.txt");
        std::fs::remove_file(&path).ok();
        let out = exec(
            "write",
            &serde_json::json!({"file_path": path, "content": "one\ntwo\n"}).to_string(),
        );
        std::fs::remove_file(&path).ok();
        assert!(out.output.contains("1 one"), "the cell keeps the body");
        assert_eq!(
            out.context.as_deref(),
            Some(tools::write_ack(&path.display().to_string(), /*created=*/ true).as_str()),
            "the model reads the ack, naming its own absolute argument"
        );
    }

    #[test]
    fn write_over_existing_content_acknowledges_an_update() {
        let path = temp_path("write-ack-over.txt");
        std::fs::write(&path, "keep\nold\n").unwrap();
        let out = exec(
            "write",
            &serde_json::json!({"file_path": path, "content": "keep\nnew\n"}).to_string(),
        );
        std::fs::remove_file(&path).ok();
        assert!(out.output.contains("2 +new"), "the cell keeps the diff");
        assert_eq!(
            out.context.as_deref(),
            Some(tools::write_ack(&path.display().to_string(), /*created=*/ false).as_str())
        );
    }

    #[test]
    fn a_write_that_changes_nothing_has_no_second_text() {
        // `No changes to …` is already the whole truth: there is no body to
        // spare the model, so the outcome stays a plain single-text ToolEnd.
        let path = temp_path("write-ack-same.txt");
        std::fs::write(&path, "same\n").unwrap();
        let out = exec(
            "write",
            &serde_json::json!({"file_path": path, "content": "same\n"}).to_string(),
        );
        std::fs::remove_file(&path).ok();
        assert!(
            out.output.starts_with("No changes to "),
            "got {}",
            out.output
        );
        assert_eq!(out.context, None);
    }

    #[test]
    fn a_failed_write_or_edit_carries_no_second_text() {
        // An error's display *is* what the model must read to recover, so the
        // split would hide the reason. Both tools return the error before
        // they can attach an ack — this pins that they keep doing so.
        let missing = temp_path("edit-no-file.txt");
        std::fs::remove_file(&missing).ok();
        let no_file = exec(
            "edit",
            &serde_json::json!({"file_path": missing, "old_string": "a", "new_string": "b"})
                .to_string(),
        );
        assert!(!no_file.ok && no_file.context.is_none(), "{no_file:?}");

        let seeded = temp_path("edit-no-match.txt");
        std::fs::write(&seeded, "abc\n").unwrap();
        let no_match = exec(
            "edit",
            &serde_json::json!({"file_path": seeded, "old_string": "zzz", "new_string": "y"})
                .to_string(),
        );
        std::fs::remove_file(&seeded).ok();
        assert!(!no_match.ok && no_match.context.is_none(), "{no_match:?}");

        // A `write` that cannot create its parent (a file stands where the
        // directory would go) fails the same way.
        let blocker = temp_path("write-blocked.txt");
        std::fs::write(&blocker, "not a dir\n").unwrap();
        let blocked = exec(
            "write",
            &serde_json::json!({"file_path": blocker.join("inside.txt"), "content": "x"})
                .to_string(),
        );
        std::fs::remove_file(&blocker).ok();
        assert!(!blocked.ok && blocked.context.is_none(), "{blocked:?}");
    }

    #[test]
    fn edit_hands_the_model_one_line_and_counts_a_replace_all() {
        let path = temp_path("edit-ack.txt");
        std::fs::write(&path, "a\na\n").unwrap();
        let out = exec(
            "edit",
            &serde_json::json!({"file_path": path, "old_string": "a", "new_string": "b", "replace_all": true}).to_string(),
        );
        std::fs::remove_file(&path).ok();
        assert!(out.output.contains("1 +b"), "the cell keeps the diff");
        assert_eq!(
            out.context.as_deref(),
            Some(tools::edit_ack(&path.display().to_string(), 2).as_str()),
            "the ack counts what `replace_all` really touched"
        );
    }

    #[test]
    fn edit_reports_a_missing_match_without_writing() {
        let path = temp_path("edit-miss.txt");
        std::fs::write(&path, "abc\n").unwrap();
        let out = exec(
            "edit",
            &serde_json::json!({"file_path": path, "old_string": "zzz", "new_string": "y"})
                .to_string(),
        );
        let after = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(!out.ok);
        assert_eq!(after, "abc\n", "the file is untouched on a failed edit");
        assert!(out.output.contains("not found"));
    }

    #[test]
    fn an_unknown_tool_is_a_recoverable_error() {
        let out = exec("teleport", "{}");
        assert!(!out.ok);
        assert!(out.output.contains("unknown tool"));
    }

    #[test]
    fn bad_arguments_are_a_recoverable_error() {
        let out = exec(tools::SHELL_TOOL, "not json");
        assert!(!out.ok);
        assert!(out.output.contains("invalid tool arguments"));
    }

    // ===== background (docs/tools/background.md) =====

    #[test]
    fn background_launch_text_names_the_session_the_companions_take_back() {
        // The id is model-facing: `bashwait` checks on the command and
        // `bashkill` stops it (docs/tools/bash-tools.md). It appears as the session
        // id and as the log's basename — twice, never as a separate label.
        let task = crate::background::LaunchedTask {
            id: "bvyo7tkbe".to_string(),
            output_path: std::path::PathBuf::from("/tmp/alter-zero-0/s1/bvyo7tkbe.output"),
        };
        assert!(background_launch_text(&task).contains(session_wait_tool()));
        assert!(background_launch_text(&task).contains(session_kill_tool()));
        for text in [
            background_launch_text(&task),
            tty_background_launch_text(&task),
        ] {
            assert!(text.contains("as session bvyo7tkbe"), "{text}");
            assert!(!text.contains("bash_session"), "{text}");
            assert_eq!(
                text.matches("bvyo7tkbe").count(),
                2,
                "the session id, and the log's basename: {text}"
            );
            assert!(
                text.contains(&task.output_path.display().to_string()),
                "the log is the model's progress channel: {text}"
            );
            assert!(text.lines().count() <= 2, "short: {text}");
        }
        assert!(
            tty_background_launch_text(&task).contains("bashsend"),
            "a terminal takes typing"
        );
    }

    #[test]
    fn background_launch_text_promises_a_completion_notice() {
        // The second line is the one the model acts on, so it states what
        // happens to *it*: the final output arrives on its own when the
        // command finishes. "You will be re-invoked" named the harness's
        // own mechanism instead — a word a model can do nothing with, and
        // one that reads as a threat of interruption rather than a promise
        // of delivery (docs/tools/background.md).
        let task = crate::background::LaunchedTask {
            id: "bash_3".to_string(),
            output_path: std::path::PathBuf::from("/tmp/tasks/bash_3.output"),
        };
        let text = background_launch_text(&task);
        assert!(
            text.contains("notified with the final output when it finishes"),
            "got {text}"
        );
        assert!(!text.contains("re-invoked"), "got {text}");
    }

    #[test]
    fn every_launch_text_gives_its_session_back() {
        let task = crate::background::LaunchedTask {
            id: "b7x2k9m1q".to_string(),
            output_path: std::path::PathBuf::from("/tmp/tasks/b0000000a.output"),
        };
        for text in [
            background_launch_text(&task),
            background_handoff_text(&task),
            tty_background_launch_text(&task),
            tty_handoff_text(&task),
        ] {
            assert_eq!(launch_text_session(&text), Some("b7x2k9m1q"), "{text}");
        }
        assert_eq!(launch_text_session("Exit code: 0"), None);
    }

    #[test]
    fn background_handoff_text_leads_with_the_user_move_over_the_launch_facts() {
        // Ctrl+B: the model expected a foreground run's full output, so the
        // handoff must say the USER moved the command, carry the launch facts
        // (interim path + completion promise) verbatim, and steer
        // the model off re-running/polling (docs/tools/background.md).
        let task = crate::background::LaunchedTask {
            id: "bash_7".to_string(),
            output_path: std::path::PathBuf::from("/tmp/tasks/bash_7.output"),
        };
        let text = background_handoff_text(&task);
        assert!(
            text.starts_with("The user moved this command to the background"),
            "got {text}"
        );
        assert!(
            text.contains(&background_launch_text(&task)),
            "the launch facts ride along verbatim: {text}"
        );
        assert!(
            text.contains("Do not run the command again"),
            "the model is steered off re-running/waiting: {text}"
        );
    }

    #[cfg(unix)]
    fn test_registry() -> (
        crate::background::BackgroundRegistry,
        tokio::sync::mpsc::UnboundedReceiver<crate::background::BgEvent>,
    ) {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let dir = std::env::temp_dir().join(format!(
            "alter-zero-exec-bg-test-{}-{seq}",
            std::process::id()
        ));
        // The helper `main()` installs, so a terminal session starts where
        // there is no `setsid` binary too (macOS).
        let helper = crate::subprocess::test_detach_helper().map(std::path::Path::to_path_buf);
        (
            crate::background::BackgroundRegistry::new(tx, dir).with_detach_helper(helper),
            rx,
        )
    }

    #[cfg(unix)]
    #[test]
    fn run_in_background_returns_a_backgrounded_launch_at_once() {
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let start = std::time::Instant::now();
        let out = executor.execute(
            &call(
                "bash",
                r#"{"command":"sleep 0.2; printf done","run_in_background":true,"description":"nap"}"#,
            ),
            &CancelToken::new(),
            &mut |_| {},
        );
        assert!(
            start.elapsed() < std::time::Duration::from_millis(150),
            "the call returns before the command finishes"
        );
        assert!(out.ok);
        let task_id = out
            .background
            .clone()
            .expect("the outcome carries the task id");
        assert!(
            task_id.starts_with('b') && task_id.len() == 9,
            "a claude-code-style id: {task_id}"
        );
        assert!(
            out.output.contains(&format!("session {task_id}")) && out.output.contains(".output"),
            "the session id bash_session takes back, and the interim file: {}",
            out.output
        );
        assert!(
            !out.output.contains("user moved"),
            "a launch the model asked for must not claim a user action: {}",
            out.output
        );
        // The registry reports the launch and, later, the completion.
        let mut saw_started = false;
        let mut saw_exit = false;
        for _ in 0..500 {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Started {
                    id,
                    from_model,
                    description,
                    ..
                }) => {
                    assert_eq!(id, task_id);
                    assert!(from_model, "an executor launch is model-launched");
                    assert_eq!(description.as_deref(), Some("nap"));
                    saw_started = true;
                }
                Ok(crate::background::BgEvent::Exited { code, killed, .. }) => {
                    assert_eq!(code, Some(0));
                    assert!(!killed);
                    saw_exit = true;
                    break;
                }
                Ok(crate::background::BgEvent::Output { .. })
                | Ok(crate::background::BgEvent::Screen { .. })
                | Ok(crate::background::BgEvent::Waiting { .. }) => {}
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        assert!(
            saw_started && saw_exit,
            "the registry reported the lifecycle"
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_in_background_without_a_registry_is_a_recoverable_error() {
        let out = exec("bash", r#"{"command":"echo hi","run_in_background":true}"#);
        assert!(!out.ok);
        assert!(out.background.is_none());
        assert!(
            out.output.contains("not available"),
            "the model is told to run it in the foreground: {}",
            out.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_background_request_hands_a_running_command_off_mid_run() {
        // The Ctrl+B path: raise the latch mid-run; the launch's wait takes
        // it and hands the session over as it stands — the outcome flips to
        // backgrounded, the model is told the user moved it, and the command
        // finishes on its own, its log holding every line (docs/tools/bash-tools.md).
        // The latch goes up once the cell shows the first line, where a user
        // presses it, never on a clock: a loaded runner can take longer than
        // any fixed delay to start the session and stream that line, and a
        // press before it hands off a tail with nothing in it.
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let mut cell = LiveCell::default();
        let mut pressed = None;
        let out = executor.execute(
            &call(
                "bash",
                r#"{"command":"printf 'early\n'; sleep 2; printf 'late\n'","wait":30}"#,
            ),
            &CancelToken::new(),
            &mut |progress| {
                cell.take(progress);
                if pressed.is_none() && cell.view.contains("early") {
                    pressed = Some(Instant::now());
                    registry.request_background();
                }
            },
        );
        let Some(pressed) = pressed else {
            panic!("the first line reached the cell: {}", out.output);
        };
        assert!(out.ok, "got {}", out.output);
        let task_id = out
            .background
            .clone()
            .expect("the outcome carries the task id");
        assert!(
            task_id.starts_with('b') && task_id.len() == 9,
            "a claude-code-style id: {task_id}"
        );
        // The model asked for a FOREGROUND run — the result must say the
        // *user* moved it, or the model keeps waiting for the full output
        // and polls the log round after round (docs/tools/background.md).
        assert!(
            out.output
                .starts_with("The user moved this command to the background"),
            "the model is told the user moved it: {}",
            out.output
        );
        let log = out
            .output
            .split_whitespace()
            .find(|word| word.ends_with(".output"))
            .expect("the log rides the handoff text")
            .to_string();
        assert!(
            out.output.contains(&format!("session {task_id}")),
            "the session id rides the handoff text: {}",
            out.output
        );
        assert!(cell.view.contains("early"), "the foreground tail ran first");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Started { started, .. }) => {
                    assert!(started <= pressed, "it ran before the press");
                }
                Ok(crate::background::BgEvent::Exited { code, .. }) => {
                    assert_eq!(code, Some(0));
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the handed-over session finishes on its own"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
        let logged = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(
            logged.contains("early") && logged.contains("late"),
            "the log holds the whole run: {logged:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_background_request_hands_a_piped_command_off_mid_run() {
        // The same Ctrl+B where no terminal can be had (docs/tools/bash-tools.md):
        // the poll loop adopts the child — the already-produced output
        // replays into the background stream. Pressed once the cell shows
        // the first line, the running-command test's rule.
        let (registry, mut rx) = test_registry();
        let registry = registry.without_terminals();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let mut cell = LiveCell::default();
        let mut pressed = None;
        let out = executor.execute(
            &call(
                "bash",
                r#"{"command":"printf 'early\n'; sleep 2; printf 'late\n'","wait":30}"#,
            ),
            &CancelToken::new(),
            &mut |progress| {
                cell.take(progress);
                if pressed.is_none() && cell.view.contains("early") {
                    pressed = Some(Instant::now());
                    registry.request_background();
                }
            },
        );
        let Some(pressed) = pressed else {
            panic!("the first line reached the cell: {}", out.output);
        };
        let task_id = out.background.clone().expect("backgrounded");
        assert!(
            out.output
                .starts_with("The user moved this command to the background")
                && out.output.contains(&format!("session {task_id}"))
                && out.output.contains(".output"),
            "{}",
            out.output
        );
        assert!(cell.view.contains("early"), "the foreground tail ran first");
        let mut replayed = String::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Started { started, .. }) => {
                    assert!(started <= pressed, "it ran before the press");
                }
                Ok(crate::background::BgEvent::Output { chunk, .. }) => replayed.push_str(&chunk),
                Ok(crate::background::BgEvent::Exited { code, .. }) => {
                    assert_eq!(code, Some(0));
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the adopted task finishes on its own"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
        assert!(
            replayed.contains("early") && replayed.contains("late"),
            "prior output replays and the tail keeps streaming: {replayed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_piped_command_that_outlives_its_wait_goes_on_as_a_session() {
        // No terminal here, but a registry to hold the command: its `wait`
        // passing hands it over, still running, never stops it
        // (docs/tools/bash-tools.md).
        let (registry, _rx) = test_registry();
        let registry = registry.without_terminals();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"echo started; sleep 2; echo done","wait":1}"#,
        );
        let id = session_of(&out.output);
        assert!(out.output.contains("started"), "{}", out.output);
        // Still running when its call returned: no exit status yet.
        assert_eq!(out.exit_code, None);
        assert!(
            out.context_text()
                .contains(&crate::pty::report::continued_note(&id)),
            "{}",
            out.context_text()
        );
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 10}).to_string(),
        );
        assert_eq!(waited.output, "Exit code: 0\ndone");
        // The call that saw the exit records it.
        assert_eq!(waited.exit_code, Some(0));
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_subagent_pipe_that_outlives_its_wait_stays_with_its_launcher() {
        let (registry, mut events) = test_registry();
        let registry = registry.without_terminals();
        let origin = crate::background::BgOrigin {
            agent_id: "a7k2m9x4q".into(),
            agent_type: "general-purpose".into(),
        };
        let executor = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(origin.clone());
        let result = exec_with(&executor, "bash", r#"{"command":"sleep 30","timeout":50}"#);
        let id = session_of(&result.output);
        let started = events.try_recv().expect("pipe session announced");
        registry.kill_all();
        assert!(
            matches!(
                &started,
                crate::background::BgEvent::Started { id: started, origin: Some(owner), .. }
                    if started == &id && owner == &origin
            ),
            "{started:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_stale_background_request_is_cleared_when_a_command_starts() {
        // A Ctrl+B that missed its command must not background the next one.
        let (registry, _rx) = test_registry();
        registry.request_background();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = executor.execute(
            &call("bash", r#"{"command":"echo hi"}"#),
            &CancelToken::new(),
            &mut |_| {},
        );
        assert!(out.ok);
        assert!(
            out.background.is_none(),
            "the stale request was dropped, the command ran in the foreground"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_subagent_executor_launches_in_background_with_its_origin() {
        // A subagent's run_in_background works like the main turn's — the
        // shell joins the shared registry — with the launcher attributed on
        // the Started event (docs/agents/agent-tool.md).
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new()
            .with_background(registry)
            .with_background_origin(crate::background::BgOrigin {
                agent_id: "a7k2m9x4q".into(),
                agent_type: "general-purpose".into(),
            });
        let out = executor.execute(
            &call(
                "bash",
                r#"{"command":"echo bg","run_in_background":true,"description":"noop"}"#,
            ),
            &CancelToken::new(),
            &mut |_| {},
        );
        assert!(out.ok, "got {}", out.output);
        assert!(out.background.is_some(), "resolves as backgrounded");
        let mut saw_origin = false;
        for _ in 0..500 {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Started { origin, .. }) => {
                    let origin = origin.expect("the launcher rides the event");
                    assert_eq!(origin.agent_id, "a7k2m9x4q");
                    assert_eq!(origin.agent_type, "general-purpose");
                    saw_origin = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        assert!(saw_origin, "the Started event carried the origin");
    }

    #[cfg(unix)]
    #[test]
    fn a_subagent_executor_never_consumes_the_ctrl_b_latch() {
        // Ctrl+B belongs to the MAIN turn's foreground command: a subagent's
        // concurrently-running bash must neither clear a pending request as
        // it starts nor take it mid-run (docs/agents/agent-tool.md).
        let (registry, _rx) = test_registry();
        registry.request_background();
        let executor = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: "a1".into(),
                agent_type: "explore".into(),
            });
        let out = executor.execute(
            &call("bash", r#"{"command":"echo hi"}"#),
            &CancelToken::new(),
            &mut |_| {},
        );
        assert!(out.ok);
        assert!(
            out.background.is_none(),
            "the pending latch never backgrounds a subagent's command"
        );
        assert!(
            registry.take_background_request(),
            "…and the latch is still raised for the main turn's runner"
        );
    }

    // --- interactive shells: `bash` with `tty`, and `bash_session`
    // (docs/tools/interactive-shell.md) ---

    #[cfg(unix)]
    fn exec_with(executor: &RealToolExecutor, name: &str, args: &str) -> ToolOutcome {
        executor.execute(&call(name, args), &CancelToken::new(), &mut |_| {})
    }

    /// The session id a running report names on its frame line.
    #[cfg(unix)]
    fn session_of(output: &str) -> String {
        let first = output.lines().next().unwrap_or_default();
        match crate::pty::report::parse_frame(first) {
            Some(crate::pty::report::Frame::Running { session, .. }) => session.to_string(),
            other => panic!("not a running frame ({other:?}): {output}"),
        }
    }

    /// Every registry event that arrives within `window`.
    #[cfg(unix)]
    fn events_within(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::background::BgEvent>,
        window: std::time::Duration,
    ) -> Vec<crate::background::BgEvent> {
        let deadline = std::time::Instant::now() + window;
        let mut events = Vec::new();
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        events
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_finishes_in_its_call_reports_its_output_as_data() {
        // Every command runs in a terminal (docs/tools/bash-tools.md), and one that
        // finishes inside its call reads exactly as a pipe's output did —
        // tabs and trailing spaces included — and is never listed.
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"tty >/dev/null && echo on-a-terminal; printf 'a\tb  \n'; exit 3"}"#,
        );
        assert!(!out.ok, "exit 3 is a failure: {}", out.output);
        assert_eq!(out.output, "Exit code: 3\non-a-terminal\na\tb  \n");
        assert_eq!(out.exit_code, Some(3));
        assert!(out.background.is_none());
        assert!(
            events_within(&mut rx, std::time::Duration::from_millis(200)).is_empty(),
            "a command that finished inside its call is never listed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_quiet_command_runs_to_its_exit_in_one_call() {
        // `sleep 3; echo done` came back `Running` after two seconds of
        // silence, then exited with nobody watching (docs/tools/bash-tools.md).
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(&executor, "bash", r#"{"command":"sleep 3; echo done"}"#);
        assert_eq!(out.output, "Exit code: 0\ndone\n");
        assert!(
            events_within(&mut rx, std::time::Duration::from_millis(200)).is_empty(),
            "nothing outlived its call"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_outlives_its_wait_keeps_running_as_a_session() {
        // A wait, not a timeout: the command is not stopped when it passes
        // (docs/tools/bash-tools.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"echo started; sleep 3; echo done","wait":1}"#,
        );
        assert!(out.ok, "{}", out.output);
        let id = session_of(&out.output);
        assert_eq!(out.output, format!("Running (session {id})\nstarted"));
        assert!(
            out.context_text()
                .ends_with(&crate::pty::report::continued_note(&id)),
            "{}",
            out.context_text()
        );
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 10}).to_string(),
        );
        assert_eq!(waited.output, "Exit code: 0\ndone");
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn long_output_in_a_terminal_keeps_both_ends_and_names_its_log() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(&executor, "bash", r#"{"command":"seq 1 30000"}"#);
        assert!(out.output.starts_with("Exit code: 0\n1\n2\n3\n"));
        assert!(
            out.output
                .contains(" lines omitted — the full output is in "),
            "the cut names the log"
        );
        assert!(out.output.ends_with("\n29999\n30000\n"));
    }

    #[cfg(unix)]
    #[test]
    fn a_long_line_in_a_terminal_is_whole_in_the_log_its_cut_names() {
        // The report named a file for the rest of the line, and the file
        // held its first 8,192 columns.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({ "command": LONG_LINE }).to_string(),
        );
        assert!(out.output.starts_with("Exit code: 0\n1,2,3,"));
        assert!(out.output.ends_with(",39999,40000,\nafter\n"));
        let log = out
            .output
            .split_once(" characters omitted — the full output is in ")
            .and_then(|(_, rest)| rest.split_once("]\n"))
            .map(|(log, _)| log)
            .expect("the cut names the log");
        assert!(std::fs::read_to_string(log).expect("the log") == long_line());
    }

    #[cfg(unix)]
    #[test]
    fn a_trailing_ampersand_starts_the_command_in_the_background() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(&executor, "bash", r#"{"command":"sleep 30 &"}"#);
        let id = out.background.clone().expect("launched in the background");
        std::thread::sleep(Duration::from_millis(600));
        assert!(
            registry.session(&id).is_some(),
            "the sleep still runs as the session"
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn bashlist_names_the_running_sessions() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let none = exec_with(&executor, BASH_LIST, "{}");
        assert!(none.ok);
        assert_eq!(none.output, "No sessions are running.");
        let out = exec_with(&executor, "bash", r#"{"command":"sleep 30","wait":0}"#);
        let id = out.background.clone().expect("backgrounded");
        let listed = exec_with(&executor, BASH_LIST, "{}");
        assert!(
            listed.output.starts_with("1 session running:")
                && listed
                    .output
                    .contains(&format!("- {id}: sleep 30 — running")),
            "{}",
            listed.output
        );
        registry.kill_all();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_list_and_a_look_say_where_a_quiet_session_stands_now() {
        use crate::pty::probe::Probe;
        // Nobody waits on a background session, and its monitor asks what it
        // is doing less and less often: a read that shows nothing, or one
        // that has ended without a word, was told of as the last look had it.
        for (command, last_seen, waiting) in [
            ("echo ready; read -r line; echo $line", Probe::Unknown, true),
            ("echo ready; exec sleep 30", Probe::Reading, false),
        ] {
            let (registry, _rx) = test_registry();
            let executor = RealToolExecutor::new().with_background(registry.clone());
            let id = exec_with(
                &executor,
                "bash",
                &serde_json::json!({ "command": command, "wait": 0 }).to_string(),
            )
            .background
            .expect("backgrounded");
            let io = registry.session(&id).expect("running").io;
            assert!(
                crate::subprocess::within(Duration::from_secs(10), || io
                    .screen_text()
                    .is_some_and(|text| text.contains("ready"))),
                "{command}: it never began"
            );
            // Told of already, and quiet for a while: its monitor leaves it
            // be.
            io.look(
                &id,
                crate::pty::report::Status::Running {
                    waiting: crate::pty::report::Waiting::No,
                },
            );
            io.quiet_for(Duration::from_secs(5));
            io.set_probe(last_seen);
            let listed = exec_with(&executor, BASH_LIST, "{}");
            io.set_probe(last_seen);
            let looked = exec_with(
                &executor,
                BASH_WAIT,
                &serde_json::json!({ "session_id": id, "wait": 0 }).to_string(),
            );
            registry.kill_all();
            for said in [listed.output, looked.output] {
                assert_eq!(
                    said.contains("waiting for input"),
                    waiting,
                    "{command}: {said}"
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_password_read_with_no_prompt_is_named_one_and_so_is_the_next() {
        // `read -s` asks without a word, and its terminal hides what is typed:
        // nothing on the screen says so, before the answer or after it.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let first = exec_with(
            &executor,
            "bash",
            r#"{"command":"read -s a; read -s b; echo \"$a $b\"","wait":10}"#,
        );
        let id = session_of(&first.output);
        let answer = |input: &str| {
            exec_with(
                &executor,
                BASH_SEND,
                &serde_json::json!({ "session_id": id, "input": input }).to_string(),
            )
        };
        let second = answer("one<Enter>");
        let done = answer("two<Enter>");
        registry.kill_all();
        for asked in [first.output, second.output] {
            assert!(asked.contains("waiting for a password"), "{asked}");
        }
        assert_eq!(done.output, "Exit code: 0\none two");
    }

    #[cfg(unix)]
    #[test]
    fn a_prompt_returns_a_session_the_next_call_answers() {
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Name? '; read n; echo \"hi $n\""}"#,
        );
        assert!(out.ok, "{}", out.output);
        let id = session_of(&out.output);
        assert_eq!(
            out.output,
            format!("Running (session {id}, waiting for input)\nName?")
        );
        let started = events_within(&mut rx, std::time::Duration::from_millis(200));
        assert!(
            started.iter().any(|e| matches!(
                e,
                crate::background::BgEvent::Started { id: started, .. } if *started == id
            )),
            "a session that outlived its call is listed: {started:?}"
        );
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "World\n"}).to_string(),
        );
        assert!(answered.ok, "{}", answered.output);
        assert_eq!(answered.output, "Exit code: 0\nName? World\nhi World");
        let ended = events_within(&mut rx, std::time::Duration::from_millis(300));
        assert!(
            ended
                .iter()
                .any(|e| matches!(e, crate::background::BgEvent::Exited { observed: true, .. })),
            "the model saw the exit, so no notice is owed: {ended:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_secret_typed_into_a_session_is_text_whatever_its_characters() {
        // The value is expanded inside the text the key notation leaves, never
        // before it (docs/slash-commands/secrets.md): expanded first, this password's `\n`
        // would be undone into a line break by the double-escape repair the
        // slipped `\\n` below triggers, its `<Up>` read as an arrow key and
        // its `&lt;` as HTML. The program reverses the line it reads, so the
        // output is exactly what was typed.
        let value = r"C:\new<Up>&lt;x";
        let mut store = crate::secrets::SecretStore::new();
        store
            .apply(&crate::secrets::SecretDraft {
                original: None,
                name: "PW".into(),
                value: Some(crate::secrets::SecretValue::new(value)),
                context: String::new(),
            })
            .unwrap();
        let (registry, _rx) = test_registry();
        let registry = registry.with_secrets(crate::secrets::SecretRegistry::new(store));
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Password: '; read -r line; printf '%s\\n' \"$line\" | rev"}"#,
        );
        let id = session_of(&out.output);
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "<secret:PW>\\n"}).to_string(),
        );
        let reversed: String = value.chars().rev().collect();
        assert!(answered.output.contains(&reversed), "{}", answered.output);
    }

    #[cfg(unix)]
    #[test]
    fn keys_naming_a_secret_that_is_not_stored_type_nothing() {
        // Typed as written, a misspelled placeholder is a wrong password at
        // the prompt — an attempt counted against the account. The check
        // reads the text the key notation leaves, so a placeholder escaped
        // as HTML is caught too (docs/slash-commands/secrets.md).
        let mut store = crate::secrets::SecretStore::new();
        store
            .apply(&crate::secrets::SecretDraft {
                original: None,
                name: "PW".into(),
                value: Some(crate::secrets::SecretValue::new("hunter22")),
                context: String::new(),
            })
            .unwrap();
        let (registry, _rx) = test_registry();
        let registry = registry.with_secrets(crate::secrets::SecretRegistry::new(store));
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Password: '; read -r line; echo \"got [$line]\""}"#,
        );
        let id = session_of(&out.output);
        for input in ["<secret:PWD>\n", "&lt;secret:PWD&gt;&lt;Enter&gt;"] {
            let refused = exec_with(
                &executor,
                BASH_SEND,
                &serde_json::json!({"session_id": id, "input": input}).to_string(),
            );
            assert!(!refused.ok, "{input}: {}", refused.output);
            assert!(
                refused
                    .output
                    .starts_with("Not run: <secret:PWD> is not a stored secret."),
                "{input}: {}",
                refused.output
            );
        }
        // Nothing reached the program: it still waits for its line.
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "ok\n"}).to_string(),
        );
        assert!(answered.output.contains("got [ok]"), "{}", answered.output);
    }

    #[cfg(unix)]
    #[test]
    fn codes_a_terminal_sends_programs_are_not_typed_and_the_model_hears_why() {
        // A model appended `\u001b[?25h` ("show the cursor") to its keys and
        // the program took it as typing (docs/tools/interactive-shell.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Name? '; read n; echo \"hi [$n]\""}"#,
        );
        let id = session_of(&out.output);
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({
                "session_id": id,
                "input": "World\u{1b}[0m<Enter>\u{1b}[?25h",
            })
            .to_string(),
        );
        assert_eq!(answered.output, "Exit code: 0\nName? World\nhi [World]");
        let context = answered
            .context
            .expect("the model is told what was dropped");
        assert!(
            context.starts_with(&answered.output)
                && context.contains("\\e[0m")
                && context.contains("\\e[?25h"),
            "{context}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn html_escaped_keys_are_pressed_and_the_model_is_told() {
        // Seen live: `&lt;Esc&gt;` for `<Esc>`, typed into vim as text.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Name? '; read n; echo \"hi [$n]\""}"#,
        );
        let id = session_of(&out.output);
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "a &amp; b&lt;Enter&gt;"}).to_string(),
        );
        assert_eq!(answered.output, "Exit code: 0\nName? a & b\nhi [a & b]");
        let context = answered.context.expect("the model is told");
        assert!(context.contains("HTML-escaped"), "{context}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn indented_lines_reach_a_program_that_takes_pastes_as_one_paste() {
        // vim, bash, Python 3.13: a program in bracketed-paste mode is sent
        // typed code the way a person pastes it, so its auto-indent leaves
        // the indentation alone (docs/tools/interactive-shell.md). This one turns
        // the mode on and shows exactly what reached it. Linux only: the
        // paste goes to the program the process table names, and elsewhere
        // none does, so on the main screen the code is typed
        // (docs/tools/interactive-shell.md *Limits*).
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let script = std::env::temp_dir().join(format!("paste-probe-{}.py", std::process::id()));
        std::fs::write(
            &script,
            "import os, tty\n\
             tty.setraw(0)\n\
             os.write(1, b'\\x1b[?2004h> ')\n\
             got = b''\n\
             while not got.endswith(b'\\x1b[201~'):\n\
             \x20   got += os.read(0, 1)\n\
             os.write(1, b'\\x1b[?2004l\\r\\n' + repr(got).encode() + b'\\r\\n')\n",
        )
        .expect("writes the probe");
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": format!("python3 {}", script.display())}).to_string(),
        );
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "def f():\n    return 1\nEND"})
                .to_string(),
        );
        std::fs::remove_file(&script).ok();
        assert!(
            typed
                .output
                .contains(r"b'def f():\x1b[200~\r    return 1\rEND\x1b[201~'"),
            "the first line typed, the rest one paste: {}",
            typed.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_wait_rides_out_a_silence_until_the_command_finishes() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"sleep 3; echo done","wait":1}"#,
        );
        let id = session_of(&out.output);
        assert!(out.output.ends_with("(no new output)"), "{}", out.output);
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 10}).to_string(),
        );
        assert_eq!(waited.output, "Exit code: 0\ndone");
    }

    #[cfg(unix)]
    #[test]
    fn kill_ends_a_session_and_says_so() {
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'ready> '; sleep 60","wait":1}"#,
        );
        let id = session_of(&out.output);
        let stopped = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(stopped.ok, "a stop the model asked for is not a failure");
        assert!(
            stopped
                .output
                .starts_with(&format!("Stopped (session {id})")),
            "{}",
            stopped.output
        );
        assert!(registry.session(&id).is_none(), "the session is gone");
        let events = events_within(&mut rx, std::time::Duration::from_millis(300));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, crate::background::BgEvent::Exited { observed: true, .. })),
            "{events:?}"
        );
    }

    /// What a terminal in line mode keeps of a line until its Enter.
    #[cfg(unix)]
    const LINE_HOLDS: usize = if cfg!(target_os = "linux") {
        4095
    } else {
        1023
    };

    /// The report of the last of `answers`, typed a call each into `command`
    /// once it reads.
    #[cfg(unix)]
    fn typed_into(command: &str, answers: &[String]) -> String {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launch = serde_json::json!({"command": command, "wait": 10}).to_string();
        let id = session_of(&exec_with(&executor, "bash", &launch).output);
        let mut report = String::new();
        for answer in answers {
            let send = serde_json::json!({"session_id": id, "input": answer}).to_string();
            report = exec_with(&executor, BASH_SEND, &send).output;
        }
        registry.kill_all();
        report
    }

    #[cfg(unix)]
    #[test]
    fn a_line_the_terminal_holds_arrives_in_one_read() {
        // A program may take its answer in one read and look no further, as
        // Node's `once('data')` does: a line that fits must not be parted.
        let line = "x".repeat(LINE_HOLDS);
        let read = format!("{}", LINE_HOLDS + 1);
        for answers in [
            vec![format!("{line}\n")],
            vec![format!("{line}<Enter>")],
            vec!["x".repeat(LINE_HOLDS - 100), "x".repeat(100) + "<Enter>"],
        ] {
            let report = typed_into(
                "printf 'Token: '; dd bs=65536 count=1 2>/dev/null | wc -c",
                &answers,
            );
            assert!(
                report.lines().any(|line| line.trim() == read),
                "{}",
                &report[report.len().saturating_sub(200)..]
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_line_longer_than_the_terminal_holds_arrives_whole() {
        // In line mode a terminal drops what a line holds past 4,095 bytes
        // (1,023 on macOS): a token or a one-line JSON typed at a prompt
        // reached the program cut, and nobody was told.
        let shell = "printf 'Token: '; read -r x; echo; echo \"got ${#x} ${x: -6}\"";
        // A byte at a time, as Python's `input()` and zsh's `read` do: the
        // end of the input is wherever a read comes back empty.
        let bytes = "printf 'Token: '; x=$(dd bs=1 count=10001 2>/dev/null); echo; \
                     echo \"got ${#x} ${x: -6}\"";
        for (setup, reader) in [
            ("", shell),
            ("", bytes),
            // A terminal with no end-of-file character to hand a line over.
            ("stty eof undef; ", shell),
            ("stty eof undef; ", bytes),
        ] {
            let line = format!("{}-final\n", "x".repeat(9_994));
            let command = format!("{setup}{reader}");
            let report = typed_into(&command, std::slice::from_ref(&line));
            assert!(
                report.contains("got 10000 -final"),
                "{command}: {}",
                &report[report.len().saturating_sub(200)..]
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_line_typed_in_two_calls_counts_what_the_first_left_on_it() {
        let half = "x".repeat(LINE_HOLDS - 100);
        let report = typed_into(
            "printf 'Token: '; read -r x; echo; echo \"got ${#x} ${x: -6}\"",
            &[half.clone(), format!("{half}-final\n")],
        );
        let whole = format!("got {} -final", 2 * half.len() + 6);
        assert!(
            report.contains(&whole),
            "{whole}: {}",
            &report[report.len().saturating_sub(200)..]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_long_line_leaves_the_terminals_settings_as_they_were() {
        let report = typed_into(
            "stty eof undef; before=$(stty -g); printf 'Token: '; read -r x; echo; \
             [ \"$(stty -g)\" = \"$before\" ] && echo \"${#x}, unchanged\"",
            &[format!("{}\n", "x".repeat(3 * LINE_HOLDS))],
        );
        assert!(
            report.contains(&format!("{}, unchanged", 3 * LINE_HOLDS)),
            "{}",
            &report[report.len().saturating_sub(200)..]
        );
    }

    #[cfg(unix)]
    #[test]
    fn kill_asks_the_command_to_stop_before_it_insists() {
        // A server that cleans up on SIGTERM gets to (docs/tools/bash-tools.md): a
        // `docker compose up` killed outright leaves its containers running.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let marker = temp_path("graceful-stop");
        let command = format!(
            "trap 'echo cleaned > {}; exit 0' TERM; trap '' INT; echo up; while :; do sleep 0.1; done",
            marker.display()
        );
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 0}).to_string(),
        );
        let id = out.background.clone().expect("backgrounded");
        std::thread::sleep(Duration::from_millis(400));
        let started = std::time::Instant::now();
        let stopped = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(
            stopped
                .output
                .starts_with(&format!("Stopped (session {id})")),
            "{}",
            stopped.output
        );
        assert!(started.elapsed() < Duration::from_secs(4));
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap_or_default().trim(),
            "cleaned",
            "SIGTERM reached the command, and it cleaned up"
        );
        std::fs::remove_file(&marker).ok();
        // One that ignores both is killed anyway.
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"trap '' INT TERM; while :; do sleep 0.1; done","wait":0}"#,
        );
        let id = out.background.clone().expect("backgrounded");
        std::thread::sleep(Duration::from_millis(400));
        let stopped = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(
            stopped.output.starts_with("Stopped (session"),
            "{}",
            stopped.output
        );
        assert!(registry.session(&id).is_none(), "gone");
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_kill_hangs_up_on_what_heeds_nothing_else() {
        // An interactive shell ignores SIGINT and SIGTERM and ends when its
        // terminal goes: `docker run -it … bash` killed outright leaves its
        // container running.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let marker = temp_path("hung-up");
        std::fs::remove_file(&marker).ok();
        let command = format!(
            "trap '' INT TERM; trap 'echo hung up > {}; exit 0' HUP; echo up; \
             while :; do sleep 0.1; done",
            marker.display()
        );
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 0}).to_string(),
        );
        let id = out.background.clone().expect("backgrounded");
        std::thread::sleep(Duration::from_millis(400));
        let stopped = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(
            stopped.output.starts_with("Stopped (session"),
            "{}",
            stopped.output
        );
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap_or_default().trim(),
            "hung up",
            "the hangup reached it"
        );
        std::fs::remove_file(&marker).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_back_at_its_prompt_is_not_given_the_whole_grace() {
        // It took the Ctrl+C for a cancelled line and prompts again: nothing
        // is winding down, so the next signal need not wait.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"bash --norc --noprofile -i","wait":10}"#,
        );
        let id = session_of(&out.output);
        let started = std::time::Instant::now();
        let stopped = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(started.elapsed() < KILL_GRACE, "{:?}", started.elapsed());
        assert!(
            stopped.output.starts_with("Stopped (session"),
            "{}",
            stopped.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn input_with_kill_is_typed_first_and_the_kill_comes_after() {
        // Caught live: a model answered the last prompt and asked to stop in
        // the same call — and the stop used to win, so the answer was never
        // typed. "Type this, then end it" is what the pair means.
        let dir = tempfile::tempdir().unwrap();
        let out_file = dir.path().join("got.txt");
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = format!(
            "printf 'Sure? '; read x; echo \"got-$x\" > {}; sleep 60",
            out_file.display()
        );
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command}).to_string(),
        );
        let id = session_of(&out.output);
        let stopped = exec_with(
            &executor,
            BASH_SESSION,
            &serde_json::json!({"session_id": id, "input": "y\n", "kill": true}).to_string(),
        );
        assert_eq!(
            std::fs::read_to_string(&out_file).unwrap_or_default(),
            "got-y\n",
            "the input reached the program before the kill"
        );
        assert!(
            stopped
                .output
                .starts_with(&format!("Stopped (session {id})")),
            "{}",
            stopped.output
        );
        assert!(registry.session(&id).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn input_with_kill_reports_an_exit_the_input_caused_as_an_exit() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Sure? '; read x; echo bye"}"#,
        );
        let id = session_of(&out.output);
        let ended = exec_with(
            &executor,
            BASH_SESSION,
            &serde_json::json!({"session_id": id, "input": "y\n", "kill": true}).to_string(),
        );
        assert_eq!(ended.output, "Exit code: 0\nSure? y\nbye");
    }

    #[cfg(unix)]
    #[test]
    fn a_poll_that_sees_nothing_new_still_names_the_prompt_it_waits_at() {
        // Caught live: a model polled a waiting program ten times, each
        // report saying only "Running" — the "waiting for input" of the
        // launch had gone, and nothing reminded it what was asked.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Full name: '; read n"}"#,
        );
        let id = session_of(&out.output);
        let polled = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 1}).to_string(),
        );
        assert_eq!(
            polled.output,
            format!(
                "Running (session {id}, waiting for input)\n\
                 (no new output — still at: Full name:)"
            )
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn input_with_kill_leaves_a_program_that_asks_for_more_running() {
        // Caught live: a model sent what it thought was the last answer with
        // `kill`, the program asked one more question, and the kill threw
        // the whole session away. A program waiting on the model is not done.
        let dir = tempfile::tempdir().unwrap();
        let out_file = dir.path().join("got.txt");
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = format!(
            "printf 'A? '; read a; printf 'Sure? '; read b; echo \"$a$b\" > {}",
            out_file.display()
        );
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command}).to_string(),
        );
        let id = session_of(&out.output);
        let asked = exec_with(
            &executor,
            BASH_SESSION,
            &serde_json::json!({"session_id": id, "input": "1\n", "kill": true}).to_string(),
        );
        assert!(asked.ok, "{}", asked.output);
        let report = format!("Running (session {id}, waiting for input)\nA? 1\nSure?");
        assert_eq!(asked.output, report, "the cell: what happened");
        assert_eq!(
            asked.context,
            Some(format!("{report}\n{}", crate::pty::report::NOT_KILLED_NOTE)),
            "the model: why its kill was not carried out"
        );
        assert!(registry.session(&id).is_some(), "still running");
        let done = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y\n"}).to_string(),
        );
        assert_eq!(done.output, "Exit code: 0\nSure? y");
        assert_eq!(std::fs::read_to_string(&out_file).unwrap(), "1y\n");
    }

    #[cfg(unix)]
    #[test]
    fn typed_text_a_line_reading_prompt_has_not_received_is_pointed_out() {
        // Caught live: a model typed its answer without Enter, saw it on the
        // screen, and took it as given.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Name? '; read n; echo \"hi $n\""}"#,
        );
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "World"}).to_string(),
        );
        let report = format!("Running (session {id}, waiting for input)\nName? World");
        assert_eq!(typed.output, report);
        assert_eq!(
            typed.context,
            Some(format!(
                "{report}\n{}",
                crate::pty::report::UNSUBMITTED_NOTE
            ))
        );
        let submitted = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "<Enter>"}).to_string(),
        );
        assert_eq!(
            submitted.output, "Exit code: 0\nhi World",
            "the prompt line, already reported as it stands, is not repeated"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn bare_cat_reports_its_terminal_read_and_accepts_text_and_eof() {
        // Recent coreutils uses splice rather than read for bare cat. It
        // still asks for input without printing a prompt of its own.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(&executor, "bash", r#"{"command":"cat","wait":2}"#);
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hello\n<C-d>"}).to_string(),
        );
        registry.kill_all();
        assert!(out.output.contains("waiting for input"), "{}", out.output);
        assert_eq!(typed.output, "Exit code: 0\nhello\nhello");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_command_reading_with_no_prompt_is_seen_waiting() {
        // `read x` prints nothing: no prompt by the cursor — but the kernel
        // says it is blocked reading the terminal (`pty::probe`), so the
        // launch reports it waiting, and soon.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let started = Instant::now();
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"read x; echo \"got $x\""}"#,
        );
        assert!(
            out.output.starts_with("Running (session ") && out.output.contains("waiting for input"),
            "{}",
            out.output
        );
        assert!(
            started.elapsed() < crate::pty::settle::LINE_QUIET,
            "settled on the read, not the quiet fallback"
        );
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hi\n"}).to_string(),
        );
        assert_eq!(typed.output, "Exit code: 0\nhi\ngot hi");
    }

    /// A stand-in for `gh run watch`: the alternate screen, redrawn after
    /// each long wait, the terminal left reading whole lines, no key read.
    /// Its wait — a timed read of a pipe — blocks in `pselect6`, where the
    /// kernel probe cannot tell it from a wait on the terminal.
    #[cfg(unix)]
    const DISPLAY_LOOP: &str = "printf '\\033[?1049h'; while :; do \
        printf '\\033[H\\033[JRefreshing run status every 30 seconds. Press Ctrl+C to quit.\\n\\n\
        * v0.7.0 Release\\n'; read -t 30 -u 3 _ 3< <(sleep 60); done";

    #[cfg(unix)]
    #[test]
    fn a_display_that_reads_whole_lines_is_never_said_to_wait_for_input() {
        // The reported case (docs/tools/interactive-shell.md): `gh run watch`
        // started in the background and waited on — its screen, quiet between
        // redraws, ended the wait at once as "waiting for input", and the
        // model killed it. Nothing reads a key there: the wait rides it out,
        // and neither the list nor a launch says it waits.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": DISPLAY_LOOP, "wait": 0}).to_string(),
        );
        let id = out.background.clone().expect("backgrounded");
        std::thread::sleep(crate::pty::settle::WAIT_PROMPT_QUIET + Duration::from_millis(300));
        let started = Instant::now();
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 2}).to_string(),
        );
        assert!(
            started.elapsed() >= Duration::from_secs(2),
            "the wait ran its course: {:?}",
            started.elapsed()
        );
        assert!(
            waited
                .output
                .starts_with(&format!("Running (session {id})\nScreen (")),
            "{}",
            waited.output
        );
        assert!(waited.output.contains("Refreshing run status"));
        let listed = exec_with(&executor, BASH_LIST, "{}");
        assert!(
            listed.output.contains(&format!("- {id}: ")) && !listed.output.contains("waiting"),
            "{}",
            listed.output
        );
        // In the foreground it is a command at work, not a question.
        let launched = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": DISPLAY_LOOP, "wait": 3}).to_string(),
        );
        let frame = launched.output.lines().next().unwrap_or_default();
        assert!(
            frame.starts_with("Running (session ") && !frame.contains("waiting"),
            "{}",
            launched.output
        );
        registry.kill_all();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_busy_command_behind_a_prompt_shaped_line_is_not_waiting() {
        // `Working... ` left open while a sleep runs has a prompt's shape;
        // the kernel says every process is at work (`pty::probe`), so the
        // call waits the command out — one call, not a `Running` and a wait.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Working... '; sleep 3; echo done"}"#,
        );
        assert_eq!(out.output, "Exit code: 0\nWorking... done\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_event_loop_between_calls_behind_a_prompt_shaped_line_is_not_waiting() {
        // `Fetching... ` left open while an event loop waits on its own
        // socket — the way every Go, Node and asyncio program waits on the
        // network: the kernel sees an epoll wait on nothing that is the
        // terminal (`pty::probe::Probe::Elsewhere`), so the call waits the
        // command out instead of reporting a prompt half a second in.
        let python = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("python3").is_file())
        });
        if !python {
            eprintln!("skipped: no python3");
            return;
        }
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({
                "command": "python3 -c \"import asyncio; print('Fetching... ', end='', flush=True); \
                    asyncio.run(asyncio.sleep(3)); print('done')\""
            })
            .to_string(),
        );
        assert_eq!(out.output, "Exit code: 0\nFetching... done\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_build_that_compiles_in_silence_is_waited_out() {
        // `cargo build` on its last crate: cargo polls rustc's stdout and
        // stderr while rustc compiles and prints nothing for longer than a
        // launch's silence allowance (`LAUNCH_QUIET`). The call came back
        // `Running` ten seconds in, though the model had asked to wait for
        // the build; a parent waiting on a child at work is at work
        // (`pty::probe::verdict`), so the call runs to the exit.
        let python = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("python3").is_file())
        });
        if !python {
            eprintln!("skipped: no python3");
            return;
        }
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = r#"python3 -c 'import subprocess, sys
print("   Compiling alter-zero", flush=True)
subprocess.run([sys.executable, "-c", "import time\nt = time.time()\nwhile time.time() - t < 12: pass"], capture_output=True)
print("    Finished", flush=True)'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 30}).to_string(),
        );
        registry.kill_all();
        assert_eq!(
            out.output,
            "Exit code: 0\n   Compiling alter-zero\n    Finished\n"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_prompt_over_a_child_at_work_is_answered_at_once() {
        // A REPL over the child it started, reduced: the program asks, then
        // waits in `select` on the terminal while the child computes. Counting
        // every wait above a working child as work held the question for the
        // call's whole `wait`; a wait on the terminal is a prompt whatever the
        // children do (`pty::probe::verdict`).
        let python = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("python3").is_file())
        });
        if !python {
            eprintln!("skipped: no python3");
            return;
        }
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = r#"python3 -c 'import select, subprocess, sys
subprocess.Popen([sys.executable, "-c", "import time\nt = time.time()\nwhile time.time() - t < 20: pass"])
sys.stdout.write("Continue? ")
sys.stdout.flush()
select.select([sys.stdin], [], [])'"#;
        let started = Instant::now();
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 20}).to_string(),
        );
        let elapsed = started.elapsed();
        registry.kill_all();
        let id = session_of(&out.output);
        assert_eq!(
            out.output,
            format!("Running (session {id}, waiting for input)\nContinue?")
        );
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_line_left_open_over_a_child_that_waits_is_no_prompt() {
        // `Building... ` left open while the program waits on a child that
        // only sleeps: its poll, read off its memory, is on the child's pipes
        // and no terminal, so nothing it waits on can be typed into. The
        // call comes back `Running` when a launch's quiet runs out, never
        // `waiting for input` over a line that is no question.
        let python = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("python3").is_file())
        });
        if !python {
            eprintln!("skipped: no python3");
            return;
        }
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = r#"printf 'Building... '; python3 -c 'import subprocess; subprocess.run(["sleep", "30"], capture_output=True)'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 25}).to_string(),
        );
        registry.kill_all();
        let id = session_of(&out.output);
        assert_eq!(out.output, format!("Running (session {id})\nBuilding..."));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_node_repl_await_is_waited_for_not_taken_for_a_prompt() {
        assert_node_repl_await("node");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_node_repl_with_runtime_options_awaits_its_answer() {
        assert_node_repl_await(
            "node --max-old-space-size=4096 --max_semi_space_size=16 --expose-gc",
        );
    }

    #[cfg(target_os = "linux")]
    fn assert_node_repl_await(invocation: &str) {
        let node = std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("node").is_file()));
        if !node {
            eprintln!("skipped: no node");
            return;
        }
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(
            &executor,
            "bash",
            &serde_json::json!({
                "command": format!("NODE_REPL_HISTORY= NODE_DISABLE_COLORS=1 {invocation}"),
                "wait": 20
            })
            .to_string(),
        );
        let id = session_of(&launched.output);
        let sent = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({
                "session_id": id,
                "input": "await new Promise(r => { console.log('starting'); setTimeout(() => console.log('tick'), 700); setTimeout(() => r(42), 6000); })<Enter>"
            })
            .to_string(),
        );
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 20}).to_string(),
        );
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "6 * 9<Enter>"}).to_string(),
        );
        registry.kill_all();
        let prompt = format!("Running (session {id}, waiting for input)\n");
        assert!(launched.output.starts_with(&prompt), "{}", launched.output);
        assert!(
            sent.output
                .starts_with(&format!("Running (session {id})\n")),
            "{}",
            sent.output
        );
        assert!(
            waited.output.starts_with(&prompt) && waited.output.contains("42"),
            "{}",
            waited.output
        );
        assert!(
            answered.output.starts_with(&prompt) && answered.output.contains("54"),
            "{}",
            answered.output
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_password_prompt_put_up_between_calls_ends_the_next_wait() {
        // sudo after a wrong password: `Sorry, try again.` and a fresh
        // prompt come up after the call that typed the password returned.
        // The kernel cannot see into sudo — a timed `read -s` waits in
        // `pselect6`, blind the same way — and a wait begun after the prompt
        // sees no output of its own: only the terminal's mode, a line read
        // with echo off, says it asks (docs/tools/interactive-shell.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let script = r#"bash -c 'read -p "Continue? " a; sleep 3; read -s -t 60 -p "Password: " p; echo; echo "got ${#p}"'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script}).to_string(),
        );
        let id = session_of(&out.output);
        // A call that returns before the prompt: the legacy tool's own short
        // wait (`bashsend` would have waited the quiet stretch out and
        // returned at the prompt itself — the test below).
        let typed = exec_with(
            &executor,
            BASH_SESSION,
            &serde_json::json!({"session_id": id, "input": "y\n", "timeout": 1000}).to_string(),
        );
        assert!(
            !typed.output.contains("Password"),
            "returned before the prompt: {}",
            typed.output
        );
        let io = registry.session(&id).expect("still running").io;
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while !(registry
            .line_mode(&id)
            .is_some_and(crate::pty::spawn::LineMode::hides_input)
            && io.screen_text().unwrap_or_default().contains("Password:"))
        {
            assert!(
                Instant::now() < deadline,
                "the prompt never came up: {:?} {:?}",
                registry.line_mode(&id),
                io.screen_text()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let started = Instant::now();
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 8}).to_string(),
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "{:?}: {}",
            started.elapsed(),
            waited.output
        );
        assert_eq!(
            waited.output,
            format!(
                "Running (session {id}, waiting for a password — only bashsend can type it)\nPassword:"
            )
        );
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hunter2\n"}).to_string(),
        );
        assert_eq!(answered.output, "Exit code: 0\ngot 7");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_answer_is_waited_through_a_quiet_stretch_to_the_next_question() {
        // The program takes the answer, works quietly, then asks again: the
        // kernel sees it at work meanwhile, so the call that typed the
        // answer returns with the next question rather than a `Running`
        // (docs/tools/bash-tools.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let script = r#"read -p "Continue? " a; sleep 3; read -p "Name? " n; echo "hi $n""#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script}).to_string(),
        );
        let id = session_of(&out.output);
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y<Enter>"}).to_string(),
        );
        assert_eq!(
            answered.output,
            format!("Running (session {id}, waiting for input)\nContinue? y\nName?")
        );
        let done = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "Ada<Enter>"}).to_string(),
        );
        assert_eq!(done.output, "Exit code: 0\nName? Ada\nhi Ada");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_prompt_put_up_between_calls_ends_the_next_wait() {
        // The command works quietly, then asks — after the call that
        // started it returned, while the model was deciding what to do. The
        // kernel cannot see the timed read (`pselect6`, blind the way it is
        // behind sudo), and it is no password: a wait begun after the
        // question still ends on it, since the model has not seen it
        // (docs/tools/interactive-shell.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let script =
            r#"bash -c 'echo working; sleep 3; read -t 60 -p "Proceed? [Y/n] " a; echo "got $a"'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script, "wait": 1}).to_string(),
        );
        let id = session_of(&out.output);
        assert!(
            !out.output.contains("Proceed"),
            "returned before the question: {}",
            out.output
        );
        let io = registry.session(&id).expect("still running").io;
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while !io.screen_text().unwrap_or_default().contains("Proceed?") {
            assert!(Instant::now() < deadline, "the question never came up");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let started = Instant::now();
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 8}).to_string(),
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(6),
            "{:?}: {}",
            started.elapsed(),
            waited.output
        );
        assert_eq!(
            waited.output,
            format!("Running (session {id}, waiting for input)\nProceed? [Y/n]")
        );
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y\n"}).to_string(),
        );
        assert_eq!(answered.output, "Exit code: 0\nProceed? [Y/n] y\ngot y");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_submitted_password_is_answered_in_the_call_that_typed_it() {
        // sudo checks a password for seconds before it answers — longer
        // than a call waits on silence. The call that submitted it waits for
        // the verdict, a refusal and a fresh prompt or the command itself,
        // rather than returning "no new output" mid-check.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let script = r#"bash -c 'for i in 1 2; do read -s -t 60 -p "Password: " p; echo; sleep 3; [ "$p" = hunter2 ] && { echo ok; exit 0; }; echo "Sorry, try again."; done; exit 1'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script}).to_string(),
        );
        let id = session_of(&out.output);
        let refused = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "letmein\n"}).to_string(),
        );
        assert_eq!(
            refused.output,
            format!(
                "Running (session {id}, waiting for a password — only bashsend can type it)\n\
                 Sorry, try again.\nPassword:"
            )
        );
        let accepted = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hunter2\n"}).to_string(),
        );
        assert_eq!(accepted.output, "Exit code: 0\nok");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_password_submission_waits_past_a_hidden_progress_cursor() {
        // sudo denies the probe access to its processes, then holds the
        // terminal raw while pacman prints with its cursor hidden. Its
        // first progress frame can pause before any redraw: no animation
        // yet, but no prompt either. A non-dumpable process reproduces the
        // blind probe without sudo, a real password, or package changes.
        let python = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("python3").is_file())
        });
        if !python {
            eprintln!("skipped: no python3");
            return;
        }
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = r#"python3 -c 'import ctypes, getpass, os, time, tty
assert ctypes.CDLL(None).prctl(4, 0, 0, 0, 0) == 0
assert getpass.getpass("Password: ") == "fixture"
tty.setraw(0)
os.write(1, b"\x1b[?25l:: Synchronizing package databases...\r\n omarchy [----------] 0%")
time.sleep(1.2)
os.write(1, b"\r omarchy [##########] 100%\r\nComplete\r\n\x1b[?25h")'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 10}).to_string(),
        );
        let id = session_of(&out.output);
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "fixture\n"}).to_string(),
        );
        registry.kill_all();
        assert!(
            out.output.contains("waiting for a password"),
            "{}",
            out.output
        );
        assert!(
            answered.output.starts_with("Exit code: 0\n"),
            "the hidden progress cursor is not another prompt: {}",
            answered.output
        );
        assert!(answered.output.contains("100%"), "{}", answered.output);
        assert!(answered.output.contains("Complete"), "{}", answered.output);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_launch_that_asks_for_a_password_says_so() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let script = r#"bash -c 'read -s -t 60 -p "Password: " p; echo; echo "got ${#p}"'"#;
        let started = Instant::now();
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script}).to_string(),
        );
        assert!(
            started.elapsed() < crate::pty::settle::LINE_QUIET,
            "{:?}",
            started.elapsed()
        );
        let id = session_of(&out.output);
        assert_eq!(
            out.output,
            format!(
                "Running (session {id}, waiting for a password — only bashsend can type it)\nPassword:"
            )
        );
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hunter2\n"}).to_string(),
        );
        assert_eq!(answered.output, "Exit code: 0\ngot 7");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_password_typed_without_its_enter_leaves_the_prompt_asking() {
        // The terminal holds the line until Enter: nothing has reached the
        // program, which still asks — said at once, not on the quiet
        // fallback, beside the model's note about the missing Enter.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let script = r#"bash -c 'read -s -t 60 -p "Password: " p; echo; echo "got ${#p}"'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script}).to_string(),
        );
        let id = session_of(&out.output);
        let started = Instant::now();
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hunter2"}).to_string(),
        );
        assert!(
            started.elapsed() < crate::pty::settle::LINE_QUIET,
            "{:?}",
            started.elapsed()
        );
        assert!(
            typed.output.starts_with(&format!(
                "Running (session {id}, waiting for a password — only bashsend can type it)\n"
            )),
            "{}",
            typed.output
        );
        assert!(
            typed
                .context
                .as_deref()
                .is_some_and(|context| context.ends_with(crate::pty::report::UNSUBMITTED_NOTE)),
            "{:?}",
            typed.context
        );
        let answered = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "<Enter>"}).to_string(),
        );
        assert_eq!(answered.output, "Exit code: 0\ngot 7");
    }

    /// The refined headers a call sent, in order.
    #[cfg(unix)]
    fn titles_of(
        executor: &RealToolExecutor,
        name: &str,
        args: &str,
    ) -> (ToolOutcome, Vec<String>) {
        let mut titles = Vec::new();
        let out = executor.execute(&call(name, args), &CancelToken::new(), &mut |progress| {
            if let ToolProgress::Title(title) = progress {
                titles.push(title.to_string());
            }
        });
        (out, titles)
    }

    #[cfg(unix)]
    #[test]
    fn a_session_calls_header_names_its_command_and_shows_the_keys_typed() {
        // The header says what the keys go to, and shows them as typed — at
        // a prompt that reads with echo off too: masking there hid ordinary
        // input as often as a password (docs/tools/interactive-shell.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Code: '; stty -echo; read c; stty echo; echo; echo \"got $c\""}"#,
        );
        let id = session_of(&out.output);
        let (typed, titles) = titles_of(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "1234\n"}).to_string(),
        );
        assert_eq!(titles.len(), 1, "{titles:?}");
        assert!(titles[0].starts_with("printf 'Code: '"), "{titles:?}");
        assert!(titles[0].ends_with(" ← 1234⏎"), "{titles:?}");
        assert!(typed.output.contains("got 1234"), "{}", typed.output);
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_b_on_a_session_call_ends_the_wait_and_tells_the_model() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'working'; sleep 30","wait":1}"#,
        );
        let id = session_of(&out.output);
        let latch = registry.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            latch.request_background();
        });
        let started = std::time::Instant::now();
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 20}).to_string(),
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the wait ended at the key"
        );
        assert!(waited.ok);
        assert!(registry.session(&id).is_some(), "the session runs on");
        assert!(
            waited
                .context
                .as_deref()
                .is_some_and(|text| text.ends_with(crate::pty::report::WAIT_ENDED_NOTE)),
            "{:?}",
            waited.context
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn text_a_line_editor_holds_unsubmitted_is_pointed_out_too() {
        // Caught live: Python's REPL reads key by key (readline), so the
        // line-mode check never saw its unsubmitted line — the model polled
        // three times, "waiting for the output to flush". The echo at the
        // prompt, with the cursor right after it, is what gives it away.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let editor = r#"bash -c 'stty -icanon -echo; printf ">>> "; while IFS= read -r -s -n1 c; do printf "%s" "$c"; done'"#;
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": editor}).to_string(),
        );
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "print(1)"}).to_string(),
        );
        let report = format!("Running (session {id}, waiting for input)\n>>> print(1)");
        assert_eq!(typed.output, report);
        assert_eq!(
            typed.context,
            Some(format!(
                "{report}\n{}",
                crate::pty::report::UNSUBMITTED_NOTE
            ))
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_program_reading_key_by_key_gets_no_submit_note() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"stty -icanon -echo; printf 'key> '; k=$(dd bs=1 count=1 2>/dev/null); printf \"got $k\\nkey> \"; dd bs=1 count=1 >/dev/null 2>&1; sleep 30"}"#,
        );
        let id = session_of(&out.output);
        let pressed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "x"}).to_string(),
        );
        assert_eq!(
            pressed.output,
            format!("Running (session {id}, waiting for input)\nkey> got x\nkey>"),
            "the key already reached it"
        );
        assert_eq!(pressed.context, None, "nothing to add for the model");
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn an_empty_input_is_said_to_have_typed_nothing() {
        // A model sent `"input": ""` to accept btop's filter, read back a
        // report like any wait's, and carried on as though the key had gone
        // in — its next keys went into the filter rather than to btop.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'Name? '; read n; echo \"hi $n\""}"#,
        );
        let id = session_of(&out.output);
        let empty = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": ""}).to_string(),
        );
        assert!(
            empty
                .output
                .starts_with(&format!("Running (session {id}, waiting for input)")),
            "{}",
            empty.output
        );
        assert_eq!(
            empty.context,
            Some(format!(
                "{}\n{}",
                empty.output,
                crate::pty::report::EMPTY_INPUT_NOTE
            ))
        );
        let wait = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 1}).to_string(),
        );
        assert_eq!(
            wait.context, None,
            "no input at all is a wait, said plainly"
        );
        registry.kill_all();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_started_and_typed_into_in_one_call_reads_its_lines() {
        // Seen driving an interactive bash: `python3` and a loop for it in
        // one call went to bash as one paste — python3 started with nothing
        // to read, and the loop ran as shell commands. Typed as a person
        // types, the lines after the one that starts python3 are its to read.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"exec bash --norc --noprofile -i"}"#,
        );
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({
                "session_id": id,
                "input": "python3 -q\nfor i in range(3):\n    print(i * 7)\n\n"
            })
            .to_string(),
        );
        assert!(typed.output.contains("\n14\n"), "{}", typed.output);
        assert!(!typed.output.contains("syntax error"), "{}", typed.output);
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn keys_typed_to_a_program_reading_key_by_key_arrive_one_read_each() {
        // Seen driving top: `Mq` written at once was one read, which top
        // took for no key — it never sorted and never quit. A program in raw
        // mode on the main screen gets short text a character at a time.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"stty -icanon -echo; printf 'keys> '; while :; do k=$(dd bs=64 count=1 2>/dev/null); [ \"$k\" = q ] && exit 0; printf \"[$k]\"; done"}"#,
        );
        let id = session_of(&out.output);
        let typed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "Mq"}).to_string(),
        );
        assert_eq!(typed.output, "Exit code: 0\nkeys> [M]");
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_background_command_with_its_own_ampersand_keeps_running() {
        // `sleep 30 &` with `run_in_background: true`: the `&` would have the
        // task's shell exit at once and the task's reap stop the sleep. It
        // runs in the background as the model meant.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": "sleep 30 &", "run_in_background": true}).to_string(),
        );
        let id = out.background.clone().expect("launched in the background");
        std::thread::sleep(Duration::from_millis(600));
        assert!(
            registry.session(&id).is_some(),
            "the sleep still runs as the task"
        );
        registry.kill_all();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_command_too_long_to_start_says_how_to_run_it() {
        // Linux takes 128 KB in one argument. `Argument list too long (os
        // error 7)` names a list the model never wrote.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let command = format!("cat > /dev/null <<'EOF'\n{}\nEOF", "x".repeat(140_000));
        for wait in [1, 0] {
            let out = exec_with(
                &executor,
                "bash",
                &serde_json::json!({"command": command, "wait": wait}).to_string(),
            );
            assert!(!out.ok);
            assert_eq!(
                out.output,
                "failed to run command: it is 137 KB long, more than the system lets one \
                 command be. Put the text in a file with the write tool, and have the \
                 command read it.",
                "wait {wait}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_process_left_running_with_an_ampersand_is_named_to_the_model() {
        // `server & curl …`: the command's process stops with it, and live
        // models went looking for what they started in `top`. The model reads
        // that it was stopped, beside the output; the cell keeps the
        // command's own words. The job ignores the terminal's hangup from the
        // moment it is forked (`trap '' HUP` ahead of the `&`, inherited), so
        // it is still there when the command exits. `nohup` ignores it only
        // once it has started, and bash can exit first: the kernel hangs the
        // half-started job up, and where orphans are reaped at once (a CI
        // runner's systemd) it is gone before the check.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": "trap '' HUP; sleep 30 & echo started"}).to_string(),
        );
        assert!(out.ok, "{}", out.output);
        assert_eq!(out.output, "Exit code: 0\nstarted\n");
        assert_eq!(
            out.context_text(),
            format!("Exit code: 0\nstarted\n\n{}", tools::REAPED_NOTE)
        );
        // The terminal's hangup usually ends the job before anyone can look,
        // and the command's own words still say there was one.
        let server = r#"{"command":"sleep 30 & sleep 0.1; echo up"}"#;
        let out = exec_with(&executor, "bash", server);
        assert_eq!(
            out.context_text(),
            format!("Exit code: 0\nup\n\n{}", tools::REAPED_NOTE)
        );
        // The same from a later call, when that is the one to see the exit.
        let asking = r#"{"command":"sleep 30 & read -p 'Go? ' x; echo went","wait":10}"#;
        let id = session_of(&exec_with(&executor, "bash", asking).output);
        let out = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y\n"}).to_string(),
        );
        assert!(out.output.starts_with("Exit code: 0"), "{}", out.output);
        assert!(
            out.context_text().ends_with(tools::REAPED_NOTE),
            "{}",
            out.context_text()
        );
        // Nothing left behind, nothing said — a pipeline included.
        for command in [
            "echo done",
            "yes | head -n 1",
            "sleep 0.1",
            "sleep 0.1 & wait",
            "echo 'a & b' 2>&1",
        ] {
            let out = exec_with(
                &executor,
                "bash",
                &serde_json::json!({"command": command}).to_string(),
            );
            assert_eq!(out.context, None, "{command}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn output_sent_through_a_substitution_is_said_to_be_cut_off() {
        // The shell does not wait for what a `>(…)` runs, and the terminal's
        // hangup stops that with it: `make > >(tee log)` came back empty, the
        // log too, and the model was left to wonder.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let run = |command: &str| {
            let args = serde_json::json!({ "command": command }).to_string();
            exec_with(&executor, "bash", &args)
        };
        let out = run("echo hi > >(cat); exit 3");
        assert!(out.output.starts_with("Exit code: 3\n"), "{}", out.output);
        assert_eq!(
            out.context,
            Some(format!(
                "{}\n\n{}",
                out.output.trim_end(),
                tools::SUBSTITUTION_NOTE
            ))
        );
        assert_eq!(run("echo hi | cat").context, None);
        // Both left behind: a server that is gone matters more.
        assert!(
            run("sleep 30 & echo hi > >(cat)")
                .context_text()
                .ends_with(tools::REAPED_NOTE)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_call_that_finds_the_command_over_names_the_job_left_behind() {
        // As the call that sees it end does: the model's server is just as
        // gone when the command ended a moment before the call.
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let launched = exec_with(
            &executor,
            "bash",
            r#"{"command":"sleep 30 & sleep 0.1; echo up","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        let out = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({ "session_id": id }).to_string(),
        );
        assert_eq!(out.output, "Exit code: 0\nup\n");
        assert_eq!(
            out.context_text(),
            format!("Exit code: 0\nup\n\n{}", tools::REAPED_NOTE)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_wait_on_a_session_the_user_stops_says_who_stopped_it() {
        // `x` in the ↓ manager while the model waits on it. A command that a
        // signal killed, and no more said, reads as a crash: something to
        // start again.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let id = exec_with(&executor, "bash", r#"{"command":"sleep 30","wait":0}"#)
            .background
            .expect("backgrounded");
        let io = registry.session(&id).expect("running").io;
        let out = std::thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                let args = serde_json::json!({ "session_id": id, "wait": 20 });
                exec_with(&executor, BASH_WAIT, &args.to_string())
            });
            assert!(
                crate::subprocess::within(Duration::from_secs(10), || io
                    .unwatched_quiet()
                    .is_none()),
                "the call never began to wait"
            );
            registry.kill(&id);
            waiting.join().expect("the wait returns")
        });
        assert!(
            out.output.starts_with("Exit code: killed by signal\n"),
            "{}",
            out.output
        );
        assert!(
            out.context_text()
                .ends_with(crate::pty::report::USER_STOPPED_NOTE),
            "{}",
            out.context_text()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_id_run_together_with_more_names_the_session_it_holds() {
        // Caught live: qwen3-coder's call arrived as `"session_id":
        // "b…\nparameter=input>\n<Up>"` — its input run into the id — and
        // was told the session had exited, while the same reply listed it
        // running. It believed the first half and started btop over.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let task = registry
            .launch("sleep 30", Some("nap".into()), true)
            .expect("launches");
        let mangled = format!("{}\nparameter=input>\n<Up>", task.id);
        let out = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": mangled, "wait": 10}).to_string(),
        );
        assert!(!out.ok);
        assert!(!out.output.contains("exited"), "{}", out.output);
        assert!(
            out.output
                .contains(&format!("Session {} (sleep 30) is still running", task.id)),
            "{}",
            out.output
        );
        assert!(
            out.output
                .contains(&format!("\"session_id\": \"{}\"", task.id)),
            "{}",
            out.output
        );
        registry.kill_all();
    }

    /// A program that reads two bytes raw and prints them in hex, one space
    /// apart — on the alternate screen when `full_screen`, else at a plain
    /// prompt. `$k` goes unquoted so the shell splits it into words: GNU
    /// `od` prints ` 1b 4f`, macOS's pads its columns (`           1b  4f`).
    #[cfg(unix)]
    fn two_byte_reader(full_screen: bool) -> String {
        let (enter, leave) = if full_screen {
            (r"printf '\033[?1049h'; ", r"printf '\033[?1049l'; ")
        } else {
            ("", "")
        };
        format!(
            "{enter}stty raw -echo; printf 'keys> '; \
             k=$(dd bs=1 count=2 2>/dev/null | od -An -tx1); \
             stty sane; {leave}echo got: $k"
        )
    }

    #[cfg(unix)]
    #[test]
    fn a_key_name_sent_without_brackets_is_the_key_in_a_full_screen_program() {
        // htop's search is F3: qwen3-coder sent `"F3"`, which typed an `F`
        // and a `3`. At a line prompt the same two characters are text.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        for (full_screen, got) in [(true, "got: 1b 4f"), (false, "got: 46 33")] {
            let out = exec_with(
                &executor,
                "bash",
                &serde_json::json!({"command": two_byte_reader(full_screen)}).to_string(),
            );
            let id = session_of(&out.output);
            let pressed = exec_with(
                &executor,
                BASH_SEND,
                &serde_json::json!({"session_id": id, "input": "F3"}).to_string(),
            );
            assert!(pressed.output.contains(got), "{}", pressed.output);
        }
        registry.kill_all();
    }

    /// Wait until the registry reports session `id`'s exit as no call saw it
    /// — a background command finishing on its own.
    #[cfg(unix)]
    fn wait_for_unread_exit(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::background::BgEvent>,
        id: &str,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Exited {
                    id: exited,
                    observed: false,
                    ..
                }) if exited == id => return,
                Ok(_) => {}
                Err(_) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "session {id} never exited"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_call_into_a_session_that_just_ended_reports_its_exit() {
        // The reported race: `bash` came back at a `sudo` password prompt,
        // and the command then finished by itself while the model was
        // writing the `bashsend` that would answer it. The note saying so
        // had not reached the model, yet the call answered that the session's
        // final output "was already reported" — so the model typed into
        // nothing, and read the notice only afterwards. The call reports the
        // exit itself now: what the command printed since the model's last
        // look, under its exit code, with the model told nothing was typed —
        // and the note that would have said the same is not owed
        // (docs/tools/bash-tools.md *One notice per exit*).
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(
            &executor,
            "bash",
            r#"{"command":"sleep 0.2; echo removed","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        let sent = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hunter2<Enter>"}).to_string(),
        );
        assert!(sent.ok, "it exited 0: {}", sent.output);
        assert!(sent.output.starts_with("Exit code: 0"), "{}", sent.output);
        assert!(sent.output.contains("removed"), "{}", sent.output);
        let told = sent.context.expect("the model is told about its input");
        assert!(told.starts_with(&sent.output), "{told}");
        assert!(
            told.contains(crate::pty::report::EXITED_BEFORE_INPUT_NOTE),
            "{told}"
        );
        assert_eq!(
            registry.post_exit_notice(&id, "[background] note".into(), true),
            None,
            "the call reported the exit: no note is owed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_that_ends_as_a_call_names_it_is_reported_by_that_call_alone() {
        use crate::pty::report::{EXITED_BEFORE_INPUT_NOTE, EXITED_BEFORE_KILL_NOTE};
        // The command exits once the call has found its session and before it
        // has done a thing to it — here, as the call's header is drawn. No
        // call was waiting then, so the exit was told of by a note as well;
        // keys were refused as if the session had never been, and a kill said
        // it had stopped what had ended by itself.
        for (tool, extra, note) in [
            (BASH_WAIT, None, None),
            (BASH_SEND, Some("on<Enter>"), Some(EXITED_BEFORE_INPUT_NOTE)),
            (BASH_KILL, None, Some(EXITED_BEFORE_KILL_NOTE)),
        ] {
            let dir = tempfile::tempdir().expect("a temp dir");
            let go = dir.path().join("go");
            let (registry, mut rx) = test_registry();
            let executor = RealToolExecutor::new().with_background(registry.clone());
            let command = format!(
                "until [ -e {} ]; do sleep 0.01; done; echo bye; exit 3",
                go.display()
            );
            let id = exec_with(
                &executor,
                "bash",
                &serde_json::json!({ "command": command, "wait": 0 }).to_string(),
            )
            .background
            .expect("backgrounded");
            let io = registry.session(&id).expect("running").io;
            let mut args = serde_json::json!({ "session_id": id });
            if let Some(input) = extra {
                args["input"] = input.into();
            }
            let out = executor.execute(
                &call(tool, &args.to_string()),
                &CancelToken::new(),
                &mut |progress| {
                    if matches!(progress, ToolProgress::Title(_)) {
                        std::fs::write(&go, "").expect("lets it go");
                        let deadline = Instant::now() + Duration::from_secs(10);
                        while io.exit().is_none() {
                            assert!(Instant::now() < deadline, "{tool}: it never exited");
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                },
            );
            assert_eq!(out.output, "Exit code: 3\nbye\n", "{tool}");
            assert_eq!(out.exit_code, Some(3), "{tool}");
            assert_eq!(
                out.context,
                note.map(|note| format!("Exit code: 3\nbye\n\n{note}")),
                "{tool}"
            );
            assert!(registry.session(&id).is_none(), "{tool}: it is over");
            assert!(
                registry.claim_exit(&id, None).is_none(),
                "{tool}: the call reported the exit, and nothing of it is owed"
            );
            let exits: Vec<bool> = events_within(&mut rx, Duration::from_millis(200))
                .iter()
                .filter_map(|event| match event {
                    crate::background::BgEvent::Exited { observed, .. } => Some(*observed),
                    _ => None,
                })
                .collect();
            assert_eq!(exits, [true], "{tool}: one exit, seen by the call");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_subagents_call_into_its_session_that_just_ended_reports_its_exit() {
        // The same race inside a subagent: its shell's note went to the
        // subagent's own queue, unread, so its call claims the exit there
        // (docs/tools/bash-tools.md *One notice per exit*).
        let (agents_tx, _agents_rx) = tokio::sync::mpsc::unbounded_channel();
        let agents = crate::agents::AgentRegistry::new(agents_tx);
        let (agent, _cancel) = agents.register(crate::agents::GENERAL_PURPOSE);
        let (registry, mut rx) = test_registry();
        let registry = registry.with_agents(agents.clone());
        let executor = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: agent.clone(),
                agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            });
        let launched = exec_with(&executor, "bash", r#"{"command":"echo removed","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        let crate::agents::Route::Routed(seq) =
            agents.route_shell_note(&agent, &id, "[background] note", false, &registry)
        else {
            panic!("the launcher is running: the note is its to read");
        };
        let sent = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y<Enter>"}).to_string(),
        );
        assert!(sent.output.starts_with("Exit code: 0"), "{}", sent.output);
        assert!(sent.output.contains("removed"), "{}", sent.output);
        assert!(
            agents.take_pending_texts(&agent).is_empty(),
            "the routed note is taken back"
        );
        assert!(registry.take_retracted(seq), "and its cell is not owed");
    }

    #[cfg(unix)]
    #[test]
    fn a_kill_of_a_session_that_just_ended_reports_its_exit() {
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(&executor, "bash", r#"{"command":"exit 3","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        let killed = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(!killed.ok, "it failed by itself: {}", killed.output);
        assert!(
            killed.output.starts_with("Exit code: 3"),
            "{}",
            killed.output
        );
        assert_eq!(killed.exit_code, Some(3));
        let told = killed
            .context
            .expect("the model is told nothing was stopped");
        assert!(
            told.contains(crate::pty::report::EXITED_BEFORE_KILL_NOTE),
            "{told}"
        );
    }

    /// The `observed` of every exit event of `id`'s that arrives within
    /// `window`.
    #[cfg(unix)]
    fn exits_of(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::background::BgEvent>,
        id: &str,
        window: Duration,
    ) -> Vec<bool> {
        events_within(rx, window)
            .into_iter()
            .filter_map(|event| match event {
                crate::background::BgEvent::Exited {
                    id: exited,
                    observed,
                    ..
                } if exited == id => Some(observed),
                _ => None,
            })
            .collect()
    }

    /// The tools as a subagent runs them, over the lead's `registry`.
    #[cfg(unix)]
    fn subagent_executor(registry: &BackgroundRegistry, agent: &str) -> RealToolExecutor {
        RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: agent.to_string(),
                agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            })
    }

    #[cfg(unix)]
    #[test]
    fn a_kill_of_a_program_that_heeds_no_signal_reports_its_exit_once() {
        // It sits at a prompt through all three signals, so each wait ends on
        // the prompt — and so did the one after the `SIGKILL`, before the
        // exit was in. The report said `Stopped`, and then the exit was told
        // of again, in a turn of its own.
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(
            &executor,
            "bash",
            r#"{"command":"trap '' INT TERM HUP; read -r -p 'Name? ' name","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        let io = registry.session(&id).expect("running").io;
        assert!(
            crate::subprocess::within(Duration::from_secs(10), || io
                .screen_text()
                .is_some_and(|text| text.contains("Name?"))),
            "it never asked"
        );
        let killed = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(killed.output.starts_with("Stopped"), "{}", killed.output);
        assert!(io.exit().is_some(), "the report is of a session that ended");
        assert_eq!(
            exits_of(&mut rx, &id, Duration::from_secs(1)),
            [true],
            "one exit, which the call reported"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_kill_the_user_interrupts_is_carried_out_and_told_of_without_a_turn() {
        // Esc while `bashkill` waits for a program to clean up: the call is
        // answered `Interrupted by user` at once, so what it says is read by
        // nobody. The program still gets its time — cut short, the signals
        // came one after another and the `SIGKILL` behind them — and its end
        // is a note. The model asked for it, so the note starts no turn.
        let done = temp_path("kill-interrupted");
        let _ = std::fs::remove_file(&done);
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = format!(
            "trap 'sleep 0.5; echo cleaned >{}; exit 0' INT; echo up; while :; do sleep 0.1; done",
            done.display()
        );
        let launched = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": command, "wait": 0}).to_string(),
        );
        let id = launched.background.expect("backgrounded");
        let io = registry.session(&id).expect("running").io;
        assert!(
            crate::subprocess::within(Duration::from_secs(10), || io
                .screen_text()
                .is_some_and(|text| text.contains("up"))),
            "it never began"
        );
        let cancel = CancelToken::new();
        let killed = std::thread::scope(|scope| {
            let killing = scope.spawn(|| {
                let args = serde_json::json!({"session_id": id}).to_string();
                executor.execute(&call(BASH_KILL, &args), &cancel, &mut |_| {})
            });
            std::thread::sleep(Duration::from_millis(100));
            cancel.cancel();
            killing.join().expect("the kill returns")
        });
        assert_eq!(killed.output, "Interrupted by user");
        assert_eq!(
            std::fs::read_to_string(&done).unwrap_or_default(),
            "cleaned\n",
            "it had its time to clean up"
        );
        let _ = std::fs::remove_file(&done);
        assert_eq!(
            exits_of(&mut rx, &id, Duration::from_secs(1)),
            [false],
            "one exit, which no model has read of"
        );
        registry
            .post_exit_notice(&id, "[background] note".into(), true)
            .expect("owed");
        let notes = registry.take_pending_notices();
        assert_eq!(notes.len(), 1);
        assert!(!notes[0].from_model, "it asked for the stop itself");
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_another_conversation_saw_is_still_told_to_the_sessions_own() {
        // `bashlist` names every conversation's sessions, so a subagent can
        // wait on the lead's build. The subagent's report covered the exit,
        // and the lead, who waits for the note, was never told.
        let (registry, mut rx) = test_registry();
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let subagent = subagent_executor(&registry, "a1");
        let launched = exec_with(
            &lead,
            "bash",
            r#"{"command":"sleep 0.5; echo built","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        let args = serde_json::json!({"session_id": id, "wait": 10}).to_string();
        let seen = exec_with(&subagent, BASH_WAIT, &args);
        assert!(seen.output.starts_with("Exit code: 0"), "{}", seen.output);
        assert_eq!(
            exits_of(&mut rx, &id, Duration::from_millis(300)),
            [false],
            "the lead has yet to hear of it"
        );
        assert!(
            registry
                .post_exit_notice(&id, "[background] note".into(), true)
                .is_some(),
            "and is owed its note"
        );
        // Each is told what it has: the subagent its own report, the lead
        // its note, a third neither.
        assert_eq!(registry.take_pending_notices().len(), 1, "the lead read it");
        let own = "was already reported";
        let of_the_lead = "It is not this conversation's session: its exit is reported to the \
                           main conversation.";
        for (executor, told) in [
            (&lead, own),
            (&subagent, own),
            (&subagent_executor(&registry, "a2"), of_the_lead),
        ] {
            let again = exec_with(executor, BASH_WAIT, &args);
            assert!(again.output.contains(told), "{}", again.output);
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_the_lead_saw_owes_it_no_note_for_a_subagent_that_is_gone() {
        // The other way round: the lead waited on a subagent's session, and
        // the subagent is done. Its note would go to the lead instead, who
        // has it from the call.
        let (registry, mut rx) = test_registry();
        let launched = exec_with(
            &subagent_executor(&registry, "a1"),
            "bash",
            r#"{"command":"sleep 0.5; echo built","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let seen = exec_with(
            &lead,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 10}).to_string(),
        );
        assert!(seen.output.starts_with("Exit code: 0"), "{}", seen.output);
        assert_eq!(
            exits_of(&mut rx, &id, Duration::from_millis(300)),
            [false],
            "a subagent still running would have to be told"
        );
        assert_eq!(
            registry.post_exit_notice(&id, "[background] note".into(), true),
            None,
            "the lead has it from its call"
        );
        assert!(registry.take_pending_notices().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_wait_on_a_session_another_agent_stops_does_not_blame_the_user() {
        // Killed by a signal, and by whom: a `bashkill` is no more the user's
        // `x` than it is a crash.
        let (registry, _rx) = test_registry();
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let id = exec_with(&lead, "bash", r#"{"command":"sleep 30","wait":0}"#)
            .background
            .expect("backgrounded");
        let io = registry.session(&id).expect("running").io;
        let waited = std::thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                let args = serde_json::json!({"session_id": id, "wait": 20});
                exec_with(&lead, BASH_WAIT, &args.to_string())
            });
            assert!(
                crate::subprocess::within(Duration::from_secs(10), || io
                    .unwatched_quiet()
                    .is_none()),
                "the call never began to wait"
            );
            let killed = exec_with(
                &subagent_executor(&registry, "a1"),
                BASH_KILL,
                &serde_json::json!({"session_id": id}).to_string(),
            );
            assert!(killed.output.starts_with("Stopped"), "{}", killed.output);
            waiting.join().expect("the wait returns")
        });
        assert!(
            waited
                .context_text()
                .ends_with(crate::pty::report::AGENT_STOPPED_NOTE),
            "{}",
            waited.context_text()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_look_takes_back_the_sessions_waiting_note() {
        // A background session asked something nobody saw, so the loop
        // posted `… is waiting for input` — and the model, before reading it,
        // called the session itself. The call's report shows the prompt; the
        // note would reach the model only after its answer, so it goes
        // (docs/tools/bash-tools.md *One notice per exit*).
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(
            &executor,
            "bash",
            r#"{"command":"read -r -p 'Port in use, use another? ' answer","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Waiting { id: asking }) if asking == id => break,
                Ok(_) => {}
                Err(_) => {
                    assert!(std::time::Instant::now() < deadline, "never told");
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
        let seq = registry
            .post_waiting_notice(&id, "[background] waits".into(), true)
            .expect("nobody has looked yet");
        let looked = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 0}).to_string(),
        );
        assert!(
            looked.output.contains("use another?"),
            "the report shows the prompt: {}",
            looked.output
        );
        assert!(registry.take_pending_notices().is_empty(), "off the board");
        assert!(registry.take_retracted(seq), "and its cell is not owed");
        assert_eq!(
            registry.post_waiting_notice(&id, "[background] waits".into(), true),
            None,
            "a told prompt the model has since looked at is not news"
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_subagents_look_takes_back_the_waiting_note_in_its_queue() {
        // One level down: the subagent's session asked something, its note
        // went to the subagent's own queue, and the subagent looked before
        // its next round read it. The look showed the prompt, so the note —
        // and the cell held for it — go, as the lead's would off the board
        // (docs/tools/bash-tools.md *One notice per exit*).
        let (agents_tx, _agents_rx) = tokio::sync::mpsc::unbounded_channel();
        let agents = crate::agents::AgentRegistry::new(agents_tx);
        let (agent, _cancel) = agents.register(crate::agents::GENERAL_PURPOSE);
        let (registry, mut rx) = test_registry();
        let registry = registry.with_agents(agents.clone());
        let executor = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: agent.clone(),
                agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            });
        let launched = exec_with(
            &executor,
            "bash",
            r#"{"command":"read -r -p 'Port in use, use another? ' answer","wait":0}"#,
        );
        let id = launched.background.expect("backgrounded");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match rx.try_recv() {
                Ok(crate::background::BgEvent::Waiting { id: asking }) if asking == id => break,
                Ok(_) => {}
                Err(_) => {
                    assert!(std::time::Instant::now() < deadline, "never told");
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
        let crate::agents::Route::Routed(seq) =
            agents.route_shell_note(&agent, &id, "[background] waits", true, &registry)
        else {
            panic!("the launcher is running: the note is its to read");
        };
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let _ = exec_with(
            &lead,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 0}).to_string(),
        );
        assert!(
            agents.has_pending_inputs(&agent),
            "the lead's look takes nothing from the subagent's queue"
        );
        let looked = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 0}).to_string(),
        );
        assert!(looked.output.contains("use another?"), "{}", looked.output);
        assert!(
            agents.take_pending_texts(&agent).is_empty(),
            "the stale note is out of its queue"
        );
        assert!(registry.take_retracted(seq), "and its cell is not owed");
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_session_whose_exit_note_was_read_is_gone() {
        // The model read the notice — the exit is old news — so a later call
        // naming the session is the plain unknown-session answer.
        let (registry, mut rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(&executor, "bash", r#"{"command":"true","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        let seq = registry
            .post_exit_notice(&id, "[background] note".into(), true)
            .expect("owed");
        assert_eq!(registry.take_pending_notices()[0].seq, seq, "read");
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(!waited.ok);
        assert!(
            waited.output.starts_with(&format!(
                "Session {id} is no longer running — it completed (exit code 0), and its \
                 final output was already reported."
            )),
            "{}",
            waited.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_whose_exit_a_report_covered_says_so() {
        // A `bashwait` reported `Exit code: 0` — no note was owed — so a later
        // call of the same conversation naming the session is told the output
        // was reported, and a stop the model's own `bashkill` escalated to is
        // not blamed on the user.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(&executor, "bash", r#"{"command":"sleep 1","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id, "wait": 10}).to_string(),
        );
        assert!(
            waited.output.starts_with("Exit code: 0"),
            "{}",
            waited.output
        );
        let again = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(
            again.output.starts_with(&format!(
                "Session {id} is no longer running — it completed (exit code 0), and its \
                 final output was already reported."
            )),
            "{}",
            again.output
        );
        let stubborn = exec_with(
            &executor,
            "bash",
            r#"{"command":"trap '' INT TERM; sleep 30","wait":0}"#,
        );
        let stubborn = stubborn.background.expect("backgrounded");
        let stopped = exec_with(
            &executor,
            BASH_KILL,
            &serde_json::json!({"session_id": stubborn}).to_string(),
        );
        assert!(stopped.output.starts_with("Stopped"), "{}", stopped.output);
        let after = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": stubborn, "input": "y<Enter>"}).to_string(),
        );
        assert!(
            after.output.starts_with(&format!(
                "Session {stubborn} is no longer running — it was stopped by an agent, and its \
                 final output was already reported."
            )),
            "{}",
            after.output
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_subagents_note_the_board_took_is_the_leads_to_have_read() {
        // Its launcher settled before the exit, so the note went to the
        // lead's board instead (docs/agents/agent-tool.md): the lead read it, and a
        // later call of the lead's naming the session was reported to.
        let (registry, mut rx) = test_registry();
        let subagent = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: "a1".to_string(),
                agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            });
        let launched = exec_with(&subagent, "bash", r#"{"command":"true","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        registry
            .post_exit_notice(&id, "[background] note".into(), true)
            .expect("owed");
        assert_eq!(registry.take_pending_notices().len(), 1, "the lead read it");
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let waited = exec_with(
            &lead,
            BASH_WAIT,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(
            waited.output.starts_with(&format!(
                "Session {id} is no longer running — it completed (exit code 0), and its \
                 final output was already reported."
            )),
            "{}",
            waited.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_subagents_call_into_the_leads_ended_session_says_whose_it_is() {
        // The lead's session ended unheard, and a subagent named it. Its note
        // is the lead's to read, so the call claims nothing — and must not
        // answer "already reported or never existed" either: it was reported
        // to nobody yet, and certainly existed (docs/tools/bash-tools.md).
        let (registry, mut rx) = test_registry();
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let launched = exec_with(&lead, "bash", r#"{"command":"echo removed","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        let subagent = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: "a1".to_string(),
                agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            });
        let sent = exec_with(
            &subagent,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y<Enter>"}).to_string(),
        );
        assert!(!sent.ok);
        assert!(
            sent.output.starts_with(&format!(
                "Session {id} is no longer running — it completed (exit code 0), so this call \
                 did nothing. It is not this conversation's session: its exit is reported to \
                 the main conversation."
            )),
            "{}",
            sent.output
        );
        assert!(
            registry
                .post_exit_notice(&id, "[background] note".into(), true)
                .is_some(),
            "the lead is still owed its note"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_leads_call_into_a_subagents_ended_session_says_whose_it_is() {
        let (agents_tx, _agents_rx) = tokio::sync::mpsc::unbounded_channel();
        let agents = crate::agents::AgentRegistry::new(agents_tx);
        let (agent, _cancel) = agents.register(crate::agents::GENERAL_PURPOSE);
        let (registry, mut rx) = test_registry();
        let registry = registry.with_agents(agents.clone());
        let subagent = RealToolExecutor::new()
            .with_background(registry.clone())
            .with_background_origin(crate::background::BgOrigin {
                agent_id: agent.clone(),
                agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            });
        let launched = exec_with(&subagent, "bash", r#"{"command":"exit 2","wait":0}"#);
        let id = launched.background.expect("backgrounded");
        wait_for_unread_exit(&mut rx, &id);
        assert!(matches!(
            agents.route_shell_note(&agent, &id, "[background] note", false, &registry),
            crate::agents::Route::Routed(_)
        ));
        let lead = RealToolExecutor::new().with_background(registry.clone());
        let killed = exec_with(
            &lead,
            BASH_KILL,
            &serde_json::json!({"session_id": id}).to_string(),
        );
        assert!(
            killed.output.starts_with(&format!(
                "Session {id} is no longer running — it failed (exit code 2), so this call did \
                 nothing. It is not this conversation's session: its exit is reported to agent \
                 {agent}."
            )),
            "{}",
            killed.output
        );
        assert_eq!(
            agents.take_pending_texts(&agent),
            ["[background] note"],
            "the agent still reads its own note"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_unknown_session_lists_the_running_ones() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let none = exec_with(&executor, BASH_WAIT, r#"{"session_id":"bnope"}"#);
        assert!(!none.ok);
        assert!(none.output.contains("bnope"), "{}", none.output);
        assert!(
            none.output.contains("No sessions are running"),
            "{}",
            none.output
        );
        let task = registry
            .launch("sleep 30", Some("nap".into()), true)
            .expect("launches");
        let listed = exec_with(&executor, BASH_WAIT, r#"{"session_id":"bnope"}"#);
        assert!(
            listed.output.contains(&format!("{} (sleep 30)", task.id)),
            "{}",
            listed.output
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_background_launch_returns_its_session_at_once() {
        // `wait: 0`: the command starts in a terminal of its own and the call
        // returns at once, naming the session — which takes typing like any
        // other (docs/tools/bash-tools.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let out = exec_with(&executor, "bash", r#"{"command":"cat","wait":0}"#);
        assert!(out.ok, "{}", out.output);
        let id = out.background.clone().expect("resolves as backgrounded");
        assert!(
            out.output.contains(&format!("session {id}")),
            "{}",
            out.output
        );
        for tool in ["bashwait", "bashsend", "bashkill", ".output"] {
            assert!(out.output.contains(tool), "{tool}: {}", out.output);
        }
        let echoed = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "hello<Enter>"}).to_string(),
        );
        assert!(
            echoed.output.ends_with("hello\nhello"),
            "the terminal's echo, then cat's copy: {}",
            echoed.output
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_background_pipe_command_takes_ctrl_c_but_no_typing() {
        // Where no terminal can be had, a background command runs on a pipe:
        // nothing to type into, but a <C-c> still interrupts it.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.without_terminals());
        let out = exec_with(&executor, "bash", r#"{"command":"sleep 30","wait":0}"#);
        let id = out.background.expect("backgrounded");
        let refused = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "y<Enter>"}).to_string(),
        );
        assert!(!refused.ok);
        assert!(
            refused.output.contains("runs on a pipe"),
            "{}",
            refused.output
        );
        // The child needs its moment to lead its own group (see the
        // registry's own interrupt test).
        std::thread::sleep(std::time::Duration::from_millis(300));
        let interrupted = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "<C-c>"}).to_string(),
        );
        assert!(
            interrupted.output.starts_with("Exit code:"),
            "SIGINT ended it: {}",
            interrupted.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_background_pipe_commands_lines_read_back_as_it_wrote_them() {
        // `python3 -m http.server` in the background, stopped with <C-c>:
        // the report's second line began where its first one ended.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry);
        let out = exec_with(
            &executor,
            "bash",
            r#"{"command":"printf 'GET / 200\\nServing HTTP\\n'; sleep 30","run_in_background":true}"#,
        );
        let id = out.background.expect("backgrounded");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let stopped = exec_with(
            &executor,
            BASH_SEND,
            &serde_json::json!({"session_id": id, "input": "<C-c>"}).to_string(),
        );
        assert!(
            stopped.output.contains("\nGET / 200\nServing HTTP"),
            "{}",
            stopped.output
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_tty_launch_takes_its_session_down() {
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let cancel = CancelToken::new();
        let canceller = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            canceller.cancel();
        });
        let start = std::time::Instant::now();
        let out = executor.execute(
            &call("bash", r#"{"command":"sleep 60"}"#),
            &cancel,
            &mut |_| {},
        );
        assert!(!out.ok);
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
        // The kill is immediate; the monitor lets go of the task a moment
        // later, once it has reaped the process.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !registry.sessions().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "nothing left running: {:?}",
                registry.sessions()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_calls_cell_redraws_a_progress_bar_in_place() {
        // The running cell streams what the report will say: the bar is one
        // row replaced as it moves, never its every frame
        // (docs/tools/interactive-shell.md).
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let command = r"printf 'fetching\n'; for p in 10 40 70 100; do printf '\r%3d%%' $p; sleep 0.2; done; printf '\n'";
        let mut view = String::new();
        let mut live_len = 0;
        let mut frames = Vec::new();
        let out = executor.execute(
            &call("bash", &serde_json::json!({"command": command}).to_string()),
            &CancelToken::new(),
            &mut |progress| {
                if let ToolProgress::Screen { settled, live } = progress {
                    live_len = crate::app::apply_tool_screen(&mut view, live_len, settled, live);
                    frames.push(view.clone());
                }
            },
        );
        assert_eq!(out.output, "Exit code: 0\nfetching\n100%\n");
        assert!(
            frames.iter().any(|frame| frame == "fetching\n 40%"),
            "the bar streamed as it moved: {frames:?}"
        );
        assert!(
            frames.iter().all(|frame| frame.matches('%').count() <= 1),
            "one row per bar, never two frames at once: {frames:?}"
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_relayed_progress_display_is_waited_out_and_reported_once() {
        // `sudo pacman -Syy` as its terminal sees it: sudo relays with the
        // terminal raw and its output processing off, and pacman redraws its
        // download bars in place, parking the cursor at the start of a bar
        // between updates. Neither is a prompt — a wait rides it out to the
        // exit — and a look carries only the lines that changed since the
        // previous one, so the finished bars are not repeated.
        let (registry, _rx) = test_registry();
        let executor = RealToolExecutor::new().with_background(registry.clone());
        let script = concat!(
            r"stty raw -echo; ",
            r"printf ':: Synchronizing package databases...\r\n core\r\n extra\r\n multilib\r\n'; ",
            r"printf '\033[3F core     100%%\r\033[2E multilib 100%%\r\033[1F extra      10%%\r'; ",
            r"sleep 2.5; printf ' extra      50%%\r'; sleep 0.8; ",
            r"printf ' extra     100%%\r\033[2E'",
        );
        let launch = exec_with(
            &executor,
            "bash",
            &serde_json::json!({"command": script, "wait": 1}).to_string(),
        );
        let first = launch.output.lines().next().unwrap_or_default();
        let Some(crate::pty::report::Frame::Running { session, waiting }) =
            crate::pty::report::parse_frame(first)
        else {
            panic!("still running at the launch's return: {}", launch.output);
        };
        assert_eq!(
            waiting,
            crate::pty::report::Waiting::No,
            "a relay's raw terminal is no prompt: {}",
            launch.output
        );
        assert!(
            launch
                .output
                .ends_with(" core     100%\n extra      10%\n multilib 100%"),
            "{}",
            launch.output
        );
        let session = session.to_string();
        let waited = exec_with(
            &executor,
            BASH_WAIT,
            &serde_json::json!({"session_id": session, "wait": 10}).to_string(),
        );
        assert_eq!(
            waited.output, "Exit code: 0\n extra     100%",
            "one wait to the exit, and only the bar that moved"
        );
        registry.kill_all();
    }

    #[cfg(unix)]
    #[test]
    fn sessions_need_the_registry_and_bash_runs_on_a_pipe_without_one() {
        // No registry, no sessions to hold (an embedder, a test): `bash` runs
        // on a pipe to its exit, and the companions say there is nothing to
        // continue (docs/tools/bash-tools.md).
        let out = exec("bash", r#"{"command":"echo hi"}"#);
        assert!(out.ok);
        assert_eq!(out.output, "Exit code: 0\nhi\n");
        for tool in [BASH_SEND, BASH_WAIT, BASH_KILL, BASH_SESSION] {
            let out = exec(tool, r#"{"session_id":"b1","input":"y<Enter>"}"#);
            assert!(!out.ok, "{tool}");
            assert!(
                out.output.contains("no sessions here"),
                "{tool}: {}",
                out.output
            );
        }
        let listed = exec(BASH_LIST, "{}");
        assert!(listed.ok);
        assert_eq!(listed.output, "No sessions are running.");
        let out = exec("bash", r#"{"command":"sleep 30","wait":0}"#);
        assert!(!out.ok);
        assert!(
            out.output.contains("give the command a wait"),
            "{}",
            out.output
        );
    }

    #[cfg(unix)]
    const BASH_SESSION: &str = crate::llm::tools::BASH_SESSION_TOOL_NAME;
    #[cfg(unix)]
    const BASH_SEND: &str = crate::llm::tools::BASH_SEND_TOOL;
    #[cfg(unix)]
    const BASH_WAIT: &str = crate::llm::tools::BASH_WAIT_TOOL;
    #[cfg(unix)]
    const BASH_KILL: &str = crate::llm::tools::BASH_KILL_TOOL;
    #[cfg(unix)]
    const BASH_LIST: &str = crate::llm::tools::BASH_LIST_TOOL;

    /// `command` through the pipe runner on a thread of its own — its
    /// outcome, or `None` when the call has not returned within `limit`.
    #[cfg(unix)]
    fn exec_within(command: &str, cancel: &CancelToken, limit: Duration) -> Option<ToolOutcome> {
        let (tx, rx) = std::sync::mpsc::channel();
        let args = serde_json::json!({ "command": command }).to_string();
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            let out = RealToolExecutor::new().execute(&call("bash", &args), &cancel, &mut |_| {});
            let _ = tx.send(out);
        });
        rx.recv_timeout(limit).ok()
    }

    #[cfg(unix)]
    #[test]
    fn a_job_still_flooding_the_pipe_at_the_exit_never_wedges_the_call() {
        // The command exits with a job of its own still writing as fast as
        // it can, a byte a write, so the readers fill the bounded channel
        // long before the reap is done. The reap stops the job, and the
        // fold takes what the readers hold until they reach the end of the
        // pipe before anything waits for them to finish.
        let out = exec_within(
            "yes | dd bs=1 2>/dev/null & sleep 0.3",
            &CancelToken::new(),
            Duration::from_secs(30),
        )
        .expect("the call returns");
        assert!(out.ok, "{}", &out.output[..out.output.len().min(200)]);
        assert!(
            out.context
                .as_deref()
                .is_some_and(|context| context.contains(tools::REAPED_NOTE)),
            "the job outlived the command and was stopped"
        );
    }

    /// The executor in both the ways a command runs: on a pipe, with nothing
    /// to hold a session, and in a terminal.
    #[cfg(target_os = "linux")]
    fn on_a_pipe_and_in_a_terminal() -> [(&'static str, RealToolExecutor); 2] {
        let (registry, _rx) = test_registry();
        [
            ("on a pipe", RealToolExecutor::new()),
            (
                "in a terminal",
                RealToolExecutor::new().with_background(registry),
            ),
        ]
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_process_outside_the_command_holds_neither_the_call_nor_its_readers() {
        use crate::subprocess::{Outsider, within};
        // `setsid server &`: in a session of its own it is not the command's
        // to stop, and it has the command's output open for as long as it
        // runs. On a pipe the call waited for it to let go; in a terminal the
        // call came back, and the thread reading the terminal waited on.
        for (place, executor) in on_a_pipe_and_in_a_terminal() {
            let dir = tempfile::tempdir().expect("a temp dir");
            let pid_file = dir.path().join("outsider");
            let command = format!("{}; echo done", Outsider::start("sleep 20", &pid_file));
            let began = Instant::now();
            let out = exec_with(
                &executor,
                "bash",
                &serde_json::json!({ "command": command }).to_string(),
            );
            let took = began.elapsed();
            let outsider = Outsider::at(&pid_file);
            assert_eq!(out.output, "Exit code: 0\ndone\n", "{place}");
            assert!(took < Duration::from_secs(10), "{place}: {took:?}");
            assert!(outsider.runs(), "{place}: it is not the command's to stop");
            assert!(
                within(Duration::from_secs(3), || !outsider.output_held_here()),
                "{place}: a reader still waits for it to let go"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_process_outside_the_command_that_prints_on_does_not_hold_the_call() {
        use crate::subprocess::Outsider;
        // The same, and it never stops printing: there was always more to
        // read, so the end of the command's own output never came.
        for (place, executor) in on_a_pipe_and_in_a_terminal() {
            let dir = tempfile::tempdir().expect("a temp dir");
            let pid_file = dir.path().join("outsider");
            let command = format!("{}; echo done", Outsider::start("yes", &pid_file));
            let args = serde_json::json!({ "command": command }).to_string();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(exec_with(&executor, "bash", &args));
            });
            let out = rx.recv_timeout(Duration::from_secs(20));
            drop(Outsider::at(&pid_file));
            let out = out.unwrap_or_else(|_| panic!("{place}: the call never returned"));
            assert!(out.ok, "{place}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_job_that_was_stopped_is_said_to_be() {
        use crate::subprocess::{Outsider, within};
        // Its words turn job control on: whether the job stopped is seen, and
        // one that let go of the command's streams runs on.
        for (place, executor) in on_a_pipe_and_in_a_terminal() {
            for (streams, stops) in [("", true), ("</dev/null >/dev/null 2>&1", false)] {
                let dir = tempfile::tempdir().expect("a temp dir");
                let pid_file = dir.path().join("job");
                let command = format!(
                    "set -m; sleep 60 {streams} & echo $! > {}; sleep 0.2; echo ok",
                    pid_file.display()
                );
                let out = exec_with(
                    &executor,
                    "bash",
                    &serde_json::json!({ "command": command }).to_string(),
                );
                let job = Outsider::at(&pid_file);
                assert_eq!(out.output, "Exit code: 0\nok\n", "{place}");
                let stopped = within(Duration::from_secs(if stops { 3 } else { 0 }), || {
                    !job.runs()
                });
                assert_eq!(stopped, stops, "{place}: {command}");
                let told = out.context_text().ends_with(tools::REAPED_NOTE);
                assert_eq!(told, stops, "{place}: {}", out.context_text());
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_job_in_a_group_of_its_own_stops_with_the_command_that_started_it() {
        use crate::subprocess::{Outsider, within};
        // Job control (`set -m`, `bash -i`) gives each job a process group of
        // its own, out of reach of the kill of the command's group: it ran on
        // unseen after the command, whose words say nothing of a job where a
        // script started it.
        for (place, executor) in on_a_pipe_and_in_a_terminal() {
            let dir = tempfile::tempdir().expect("a temp dir");
            let (script, pid_file) = (dir.path().join("start.sh"), dir.path().join("job"));
            std::fs::write(
                &script,
                format!(
                    "set -m\nsleep 60 &\necho $! > {}\necho started\n",
                    pid_file.display()
                ),
            )
            .expect("the script");
            let out = exec_with(
                &executor,
                "bash",
                &serde_json::json!({ "command": format!("bash {}", script.display()) }).to_string(),
            );
            let job = Outsider::at(&pid_file);
            assert_eq!(out.output, "Exit code: 0\nstarted\n", "{place}");
            assert!(
                within(Duration::from_secs(3), || !job.runs()),
                "{place}: the job outlived its command"
            );
            assert!(
                out.context_text().ends_with(tools::REAPED_NOTE),
                "{place}: {}",
                out.context_text()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn esc_stops_a_command_that_floods_its_pipe() {
        // `yes`: there is always more output to fold than the fold has
        // taken, and the loop must still look up between chunks to see the
        // Esc.
        let cancel = CancelToken::new();
        let esc = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            esc.cancel();
        });
        let out = exec_within("yes", &cancel, Duration::from_secs(30)).expect("Esc stops it");
        assert_eq!(
            out.error_kind,
            Some(crate::stream::ToolErrorKind::Interrupted)
        );
    }
}
