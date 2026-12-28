//! A local MCP server: a child process speaking newline-delimited JSON-RPC
//! on its stdio (`docs/extensions/mcp.md`).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows_spawn::Command;

use serde_json::Value;

use crate::mcp::{notification, request, with_meta};
use crate::subprocess::{self, ShellChild, ShellStdio};

use super::super::waiting::{Budget, Clock};
use super::{
    Inbox, MAX_MESSAGE_BYTES, Room, ServerEar, TransportError, cancellation, lossy_text, too_large,
};

/// How often a stopping server is looked at.
const POLL: Duration = Duration::from_millis(20);

/// How much of a stdio server's stderr is retained for a connect error.
const STDERR_TAIL_BYTES: usize = 4 * 1024;

/// How long a stopping server gets at each step — to exit once its stdin
/// closes, then once it is sent `SIGTERM` — before the next.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// A local child process speaking newline-delimited JSON-RPC on its stdio,
/// launched **detached from the TUI's terminal** — a session and process
/// group of its own ([`crate::subprocess`]'s tier walk, the one every shell
/// child takes), so a server running `sudo` or an SSH prompt fails fast on
/// `/dev/tty` instead of reading the user's keystrokes, and stopping it
/// takes everything it started.
pub struct StdioTransport {
    /// The server process; `None` once it has been shut down.
    child: Mutex<Option<ShellChild>>,
    /// The retained stderr tail — what a connect error shows.
    stderr: Arc<Mutex<String>>,
    /// The modern (2026-07-28) protocol version when the era detection
    /// settled modern — every request's params then carry the `_meta`
    /// block. Stdio has no header layer: the message body is everything.
    modern: Option<String>,
    line: Arc<Line>,
}

/// What the requests and the thread reading the server share.
struct Line {
    /// The write side: each message one line, written in order by a thread
    /// of its own, so a server that stops reading (a full pipe) costs a call
    /// its deadline rather than the turn's thread for good. Dropping it
    /// closes the server's stdin — the spec's graceful-shutdown signal.
    writer: Mutex<Option<mpsc::Sender<Message>>>,
    inbox: Inbox,
    /// Whether the server may send requests of its own, which only a legacy
    /// one may: a modern client MUST NOT send responses.
    legacy: AtomicBool,
}

/// A message on its way to the server's stdin.
struct Message {
    line: Vec<u8>,
    /// An answer's, until it is written.
    _room: Option<Room>,
    /// A request's, which may be given up on before it goes out.
    departure: Option<Arc<Departure>>,
}

impl Message {
    fn new(message: &Value) -> Self {
        let mut line = message.to_string();
        line.push('\n');
        Self {
            line: line.into_bytes(),
            _room: None,
            departure: None,
        }
    }
}

/// Whether a request that waits its turn goes out. The first to ask has it:
/// the thread that writes, which then begins its line, or whoever gave up on
/// it, and then not a byte of it is written.
#[derive(Default)]
struct Departure(AtomicBool);

impl Departure {
    fn take(&self) -> bool {
        !self.0.swap(true, Ordering::Relaxed)
    }
}

impl Line {
    /// Write `message` — `false` when the pipe is gone.
    fn send(&self, message: &Value) -> bool {
        self.queue(Message::new(message))
    }

    fn queue(&self, message: Message) -> bool {
        lock(&self.writer)
            .as_ref()
            .is_some_and(|writer| writer.send(message).is_ok())
    }

    /// One line the server wrote.
    fn read(self: &Arc<Self>, message: String) {
        let line = Arc::clone(self);
        self.inbox.take(
            message,
            self.legacy.load(Ordering::Relaxed),
            move |answer, room| {
                line.queue(Message {
                    _room: Some(room),
                    ..Message::new(&answer)
                });
            },
        );
    }
}

impl StdioTransport {
    /// Launch the configured command with piped stdio. The child inherits
    /// the session environment with the config's `env` overlaid and runs in
    /// `cwd`, in a session of its own (`detach_helper` is this binary, for
    /// the tier that re-execs it where no `setsid` binary exists); dropping
    /// the transport stops it in the background, [`Self::shutdown`] in the
    /// foreground.
    pub fn spawn(
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: Option<&std::path::Path>,
        detach_helper: Option<&std::path::Path>,
    ) -> Result<Self, TransportError> {
        let configure = stdio_configure(env, cwd);
        #[cfg(unix)]
        let spawned = {
            // `sh -c` turns a missing program into an exit after the fact;
            // report it up front, by name, instead.
            if !command_exists(command, env, cwd) {
                return Err(TransportError::Failed(format!(
                    "could not start `{command}`: not found (is it installed and on PATH?)"
                )));
            }
            subprocess::spawn_shell_with(detach_helper, &exec_line(command, args), configure)
        };
        #[cfg(windows)]
        let spawned = {
            let _ = detach_helper;
            let path = windows_path_override(env)
                .map(std::ffi::OsString::from)
                .or_else(|| std::env::var_os("PATH"));
            windows_server_program(command, cwd, path.as_deref())
                .and_then(|program| subprocess::spawn_program_with(program, args, configure))
        };
        let mut child = spawned
            .map_err(|e| TransportError::Failed(format!("could not start `{command}`: {e}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| TransportError::Failed("no stdin pipe".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| TransportError::Failed("no stdout pipe".to_string()))?;
        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(pipe) = child.stderr.take() {
            keep_tail(pipe, Arc::clone(&stderr));
        }
        let line = Arc::new(Line {
            writer: Mutex::new(Some(write_messages(stdin))),
            inbox: Inbox::default(),
            legacy: AtomicBool::new(true),
        });
        let read = Arc::clone(&line);
        std::thread::spawn(move || {
            read_messages(BufReader::new(stdout), &read);
            read.inbox.close();
        });
        Ok(Self {
            child: Mutex::new(Some(child)),
            stderr,
            modern: None,
            line,
        })
    }

    pub(super) fn clock(&self) -> &Clock {
        &self.line.inbox.clock
    }

    pub(super) fn set_modern(&mut self, version: &str) {
        self.modern = Some(version.to_string());
        self.line.legacy.store(false, Ordering::Relaxed);
    }

    pub(super) fn set_legacy(&mut self) {
        self.modern = None;
        self.line.legacy.store(true, Ordering::Relaxed);
    }

    pub(super) fn is_modern(&self) -> bool {
        self.modern.is_some()
    }

    /// [`Transport::listen`](super::Transport::listen) for stdio: the reader
    /// thread already sees every line, so what a legacy server says unasked
    /// needs nothing more. A modern (2026-07-28) server says nothing it was
    /// not asked for, so one that promised changes is asked: a
    /// `subscriptions/listen` written now and never waited on — the
    /// subscription lasts as long as the process.
    pub(super) fn listen(&self, ear: Arc<dyn ServerEar>, listen: Option<Value>) {
        self.line.inbox.ears.set(ear);
        if let (Some(listen), Some(version)) = (listen, &self.modern) {
            let id = self.line.inbox.answers.unanswered();
            let params = with_meta(listen, version);
            self.line.send(&request(id, "subscriptions/listen", params));
        }
    }

    /// The retained stderr tail — folded into a connect error so a crashing
    /// server explains itself.
    #[must_use]
    pub fn stderr_tail(&self) -> String {
        lock(&self.stderr).clone()
    }

    /// A handle on the stderr tail that outlives the transport — what a
    /// connect reads *after* the handshake failed, when there is something
    /// in it.
    #[must_use]
    pub fn stderr_handle(&self) -> Arc<Mutex<String>> {
        Arc::clone(&self.stderr)
    }

    /// Is the server running, its stdin still open?
    pub(super) fn is_alive(&self) -> bool {
        lock(&self.line.writer).is_some()
            && lock(&self.child)
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    /// Stop the server now, in the spec's order — close its stdin, give it
    /// `grace` to exit, `SIGTERM` its process group, `grace` again, then
    /// `SIGKILL` — and reap it, anything it left running in its group going
    /// with it.
    pub fn shutdown(&self, grace: Duration) {
        drop(lock(&self.line.writer).take());
        let child = lock(&self.child).take();
        if let Some(child) = child {
            stop_server(child, grace);
        }
    }

    fn send(&self, message: Message) -> Result<(), TransportError> {
        if self.line.queue(message) {
            Ok(())
        } else {
            // The writer thread is gone: the pipe broke, so the child died —
            // explain with its stderr rather than a bare broken pipe.
            Err(self.exit_error())
        }
    }

    /// A dead child's story: wait briefly for it to be reaped (so the stderr
    /// reader has drained), then report the tail — a crashing `npx` explains
    /// itself instead of reading as a bare broken pipe.
    fn exit_error(&self) -> TransportError {
        let waited = Instant::now();
        while waited.elapsed() < Duration::from_millis(500) {
            let running = lock(&self.child)
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
            if !running {
                break;
            }
            std::thread::sleep(POLL);
        }
        // One more beat for the stderr thread to flush its last read.
        std::thread::sleep(POLL);
        let tail = self.stderr_tail();
        let tail = tail.trim();
        if tail.is_empty() {
            TransportError::Failed("the server exited".to_string())
        } else {
            TransportError::Failed(format!("the server exited: {tail}"))
        }
    }

    pub(super) fn request(
        &self,
        method: &str,
        params: Value,
        budget: &Budget<'_>,
    ) -> Result<Value, TransportError> {
        // A turn already cancelled sends nothing: a side-effecting call the
        // user pressed Esc on must not run anyway.
        budget.check()?;
        let params = match &self.modern {
            Some(version) => with_meta(params, version),
            None => params,
        };
        let (id, slot) = self.line.inbox.answers.expect();
        let departure = Arc::new(Departure::default());
        let message = Message {
            departure: Some(Arc::clone(&departure)),
            ..Message::new(&request(id, method, params))
        };
        if let Err(error) = self.send(message) {
            self.line.inbox.answers.forget(id);
            return Err(error);
        }
        match budget.wait(&slot) {
            Ok(answer) => answer,
            // A closed pipe usually means the child died — say so with its
            // stderr.
            Err(TransportError::Failed(_)) => Err(self.exit_error()),
            Err(given_up) => {
                self.line.inbox.answers.forget(id);
                // Still behind what a server that stopped reading hasn't
                // taken: it hears nothing of it, and won't run it later.
                if departure.take() {
                    return Err(given_up);
                }
                // On stdio there is no stream to close, so this is the only
                // way the server learns nobody waits for it any more: a MUST
                // in 2026-07-28, the cancellation of the revisions before.
                if let Some(message) = cancellation(id, method, &given_up) {
                    self.line.send(&message);
                }
                Err(given_up)
            }
        }
    }

    pub(super) fn notify(&self, method: &str, params: Value) -> Result<(), TransportError> {
        self.send(Message::new(&notification(method, params)))
    }
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.line.inbox.ears.close();
        // Off the dropping thread — a reconnect or a disable from the UI
        // must not wait out a server's grace period.
        let writer = lock(&self.line.writer).take();
        let child = lock(&self.child).take();
        if let Some(child) = child {
            std::thread::spawn(move || {
                drop(writer);
                stop_server(child, SHUTDOWN_GRACE);
            });
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread that writes the server's stdin, and the way to it. It ends,
/// closing the pipe, once the way is dropped or a write fails.
fn write_messages(mut stdin: impl Write + Send + 'static) -> mpsc::Sender<Message> {
    let (writer, queue) = mpsc::channel::<Message>();
    std::thread::spawn(move || {
        for message in queue {
            if message.departure.is_some_and(|departure| !departure.take()) {
                continue;
            }
            if stdin
                .write_all(&message.line)
                .and_then(|()| stdin.flush())
                .is_err()
            {
                break;
            }
        }
        // Dropping `stdin` here closes the pipe: the server reads EOF.
    });
    writer
}

/// Read the server's stdout to its end, whether or not a request waits.
fn read_messages(mut stdout: impl BufRead, line: &Arc<Line>) {
    loop {
        match read_line_capped(&mut stdout, MAX_MESSAGE_BYTES) {
            Ok(Some(message)) => line.read(message),
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                line.inbox
                    .answers
                    .blame(TransportError::Failed(e.to_string()));
                // The rest of the oversized line is noise — skip it, so it
                // can't fail the requests after this one too.
                if stdout.skip_until(b'\n').is_err() {
                    break;
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
}

/// Keep the end of what the server writes on its stderr, read on a thread of
/// its own — in chunks, not lines: a progress bar redrawn with `\r` never
/// ends one, and the pipe must be drained whatever the server writes, since
/// a reader that stopped would leave it to die of `EPIPE` on its next log
/// line.
fn keep_tail(mut stderr: impl Read + Send + 'static, tail: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match stderr.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let mut tail = lock(&tail);
                    tail.push_str(&String::from_utf8_lossy(&chunk[..n]));
                    if tail.len() > STDERR_TAIL_BYTES {
                        let cut = tail.len() - STDERR_TAIL_BYTES;
                        // Trim from the front on a char boundary.
                        let cut = (cut..tail.len())
                            .find(|i| tail.is_char_boundary(*i))
                            .unwrap_or(0);
                        tail.drain(..cut);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
}

/// Read one line of at most `cap` bytes (its `\n` dropped), decoded lossily
/// — invalid UTF-8 from a misbehaving server costs a replacement character,
/// not the stream. `Ok(None)` at the end of the stream; an error for a failed
/// read or a longer line.
fn read_line_capped(reader: &mut impl BufRead, cap: usize) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    let read = reader.by_ref().take(limit).read_until(b'\n', &mut buf)?;
    if read == 0 {
        return Ok(None);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
    } else if buf.len() > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            too_large(cap),
        ));
    }
    Ok(Some(lossy_text(buf)))
}

/// The spec's shutdown sequence for a server whose stdin is already closed:
/// `grace` to exit on its own, `SIGTERM` to its process group and `grace`
/// again, then `SIGKILL`. A server that exits cleanly still has its group
/// cleared — an `npx` wrapper's real server, a `sleep &` it forgot.
#[cfg(unix)]
fn stop_server(mut child: ShellChild, grace: Duration) {
    if wait_exit(&mut child, grace) {
        if subprocess::group_outlives(&child) {
            signal_group(&child, rustix::process::Signal::TERM);
            std::thread::sleep(POLL * 5);
            subprocess::kill_process_group(&mut child);
        }
        return;
    }
    signal_group(&child, rustix::process::Signal::TERM);
    if !wait_exit(&mut child, grace) || subprocess::group_outlives(&child) {
        subprocess::kill_process_group(&mut child);
    }
}

#[cfg(windows)]
fn stop_server(mut child: ShellChild, grace: Duration) {
    // Closing stdin is still the graceful step. Terminate the job after it
    // even when the leader exited on its own: a descendant may still live.
    wait_exit(&mut child, grace);
    subprocess::kill_process_group(&mut child);
}

/// Wait up to `grace` for `child` to exit (reaping it) — `true` if it did.
fn wait_exit(child: &mut ShellChild, grace: Duration) -> bool {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if started.elapsed() < grace => std::thread::sleep(POLL),
            Ok(None) | Err(_) => return false,
        }
    }
}

/// Send `signal` to `child`'s process group — the server leads its own
/// (`setsid`, or `process_group(0)` on the attached tier), so its pid is the
/// group's. Best-effort, like every other kill here.
#[cfg(unix)]
fn signal_group(child: &ShellChild, signal: rustix::process::Signal) {
    if let Some(pgid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pgid, signal);
    }
}

/// The shell line a stdio server is launched with: `exec` and the command
/// line, each word quoted for a POSIX shell — the shell *becomes* the
/// server, so the pid the tier walk returns is the server's own.
#[cfg(unix)]
fn exec_line(command: &str, args: &[String]) -> String {
    let mut line = String::from("exec");
    for word in std::iter::once(command).chain(args.iter().map(String::as_str)) {
        line.push(' ');
        line.push_str(&shell_word(word));
    }
    line
}

/// One word quoted for a POSIX shell: bare when it holds only characters no
/// shell treats specially, else single-quoted with `'` written `'\''`.
#[cfg(unix)]
fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./=:,@%+-".contains(&b));
    if plain {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Is `command` something the launch can run — a path to an executable
/// file (relative ones against `cwd`), or a program on the `PATH` the
/// server will get (the config's own, else the session's)?
#[cfg(unix)]
fn command_exists(
    command: &str,
    env: &BTreeMap<String, String>,
    cwd: Option<&std::path::Path>,
) -> bool {
    use crate::subprocess::{find_on_path, is_executable_file};
    if command.contains('/') {
        let path = std::path::Path::new(command);
        return match cwd {
            Some(cwd) if path.is_relative() => is_executable_file(&cwd.join(path)),
            _ => is_executable_file(path),
        };
    }
    let path = env
        .get("PATH")
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATH"));
    find_on_path(command, path.as_deref(), is_executable_file).is_some()
}

/// Windows environment keys are case-insensitive. Use the last matching key
/// in the same order as `stdio_configure` applies the overlays.
#[cfg(any(windows, test))]
fn windows_path_override(env: &BTreeMap<String, String>) -> Option<&str> {
    env.iter()
        .rev()
        .find_map(|(key, value)| key.eq_ignore_ascii_case("PATH").then_some(value.as_str()))
}

/// Resolve to an explicit executable path. Passing a bare name to
/// windows-spawn would search the parent's PATH even after the configured
/// PATH was exhausted, and would not resolve a relative path against `cwd`.
#[cfg(windows)]
fn windows_server_program(
    command: &str,
    cwd: Option<&std::path::Path>,
    path: Option<&std::ffi::OsStr>,
) -> std::io::Result<std::path::PathBuf> {
    use std::io::{Error, ErrorKind};
    use std::path::{Component, Path};

    let program = Path::new(command);
    let name = program
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "expected a Windows .exe program"))?;
    let bare = program.as_os_str() == name;
    let mut name = name.to_os_string();
    match program.extension() {
        None => name.push(".exe"),
        Some(ext) if ext.eq_ignore_ascii_case("exe") => {}
        Some(_) => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Windows stdio requires an .exe; .cmd and .bat launchers are not supported (use the native executable, such as node.exe with the server script as an argument)",
            ));
        }
    }
    let found = if bare {
        path.into_iter()
            .flat_map(std::env::split_paths)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&name))
            .find(|candidate| candidate.is_file())
    } else {
        let program = program.with_file_name(name);
        let absolute = if program.is_absolute() {
            program
        } else if matches!(
            program.components().next(),
            Some(Component::Prefix(_) | Component::RootDir)
        ) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "use an absolute or cwd-relative .exe path",
            ));
        } else {
            std::path::absolute(cwd.unwrap_or_else(|| Path::new(".")))?.join(program)
        };
        absolute.is_file().then_some(absolute)
    };
    found.ok_or_else(|| {
        Error::new(
            ErrorKind::NotFound,
            "no .exe found at that path or on PATH; .cmd and .bat launchers are not supported",
        )
    })
}

/// What every tier's `Command` gets before a stdio server's launch: stdin
/// piped (the shared detach default is `/dev/null`), the config's `env`
/// over the session's — the herdr pane id already dropped by the tier
/// (`docs/cli/herdr.md`; a server can be an agent whose herdr hook would take
/// the TUI's pane over), so only a config that sets it on purpose passes
/// one — and `cwd`.
fn stdio_configure(
    env: &BTreeMap<String, String>,
    cwd: Option<&std::path::Path>,
) -> impl Fn(&mut Command) + use<> {
    let env = env.clone();
    let cwd = cwd.map(std::path::Path::to_path_buf);
    move |cmd: &mut Command| {
        cmd.stdin(ShellStdio::piped())
            .stdout(ShellStdio::piped())
            .stderr(ShellStdio::piped());
        for (key, value) in &env {
            cmd.env(key, value);
        }
        if let Some(cwd) = &cwd {
            cmd.current_dir(cwd);
        }
    }
}

#[cfg(test)]
mod tests;
