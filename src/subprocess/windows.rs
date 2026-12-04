//! Captured PowerShell and job-owned children (`docs/architecture/windows.md`).

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::{Arc, OnceLock};

use windows_spawn::{
    Child, ChildStderr, ChildStdin, ChildStdout, Command, CreationFlags, Job, SpawnOptions, Stdio,
};

/// A detached Windows child and the Job Object owning its whole process tree.
#[derive(Debug)]
pub struct ShellChild {
    job: Arc<Job>,
    child: Child,
    /// The parent's end of the stdin pipe, if requested.
    pub stdin: Option<ChildStdin>,
    /// The parent's end of the stdout pipe, if requested.
    pub stdout: Option<ChildStdout>,
    /// The parent's end of the stderr pipe, if requested.
    pub stderr: Option<ChildStderr>,
}

impl ShellChild {
    /// The initial process's ID (not used to stop it).
    #[must_use]
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Poll for the initial process's exit.
    ///
    /// # Errors
    /// The underlying process-status error.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Close stdin and wait for the initial process.
    ///
    /// # Errors
    /// The underlying wait or process-status error.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        drop(self.stdin.take());
        self.child.wait()
    }

    /// An owned stop target for a background worker, independent of the PID.
    pub(crate) fn job(&self) -> Arc<Job> {
        Arc::clone(&self.job)
    }

    pub(super) fn stop(&mut self) {
        if self.job.terminate(1).is_err() {
            let _ = self.child.kill();
        }
        let _ = self.wait();
    }
}

/// Spawn an executable (not a `cmd`/`bat` script) with separate arguments and
/// no console. The callback can set stdio, cwd, and environment before spawn.
///
/// # Errors
/// The system error for an invalid command, missing executable or failed spawn.
pub fn spawn_program_with(
    program: impl AsRef<OsStr>,
    args: &[impl AsRef<OsStr>],
    configure: impl Fn(&mut Command),
) -> io::Result<ShellChild> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove(crate::herdr::PANE_ID_ENV);
    configure(&mut command);
    let job = Job::create()?;
    job.set_kill_on_close(true)?;
    // Attach at creation, not after spawn: even a very short script cannot
    // start a descendant before the job owns it.
    let options = SpawnOptions::new()
        .creation_flags(CreationFlags::NO_WINDOW)
        .job(&job);
    let mut child = command.spawn_with(options)?;
    Ok(ShellChild {
        job: Arc::new(job),
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        child,
    })
}

pub(super) fn tool_shell() -> &'static Path {
    static SHELL: OnceLock<PathBuf> = OnceLock::new();
    SHELL.get_or_init(|| {
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
    })
}

const COMMAND_ENV: &str = "ALTER_ZERO_POWERSHELL_COMMAND";

// `-Command` takes only our fixed, quote-free bootstrap. The script is
// passed as Unicode in a child-only variable and removed before running it:
// quotes and newlines never go through executable argument parsing, and
// unlike `-EncodedCommand` this produces normal text on PowerShell 5's stderr.
const BOOTSTRAP: &str = "\
    $ProgressPreference='SilentlyContinue'; \
    [Console]::InputEncoding=[Console]::OutputEncoding=$OutputEncoding=[Text.UTF8Encoding]::new($false); \
    $ErrorActionPreference='Stop'; \
    $script=[Environment]::GetEnvironmentVariable('ALTER_ZERO_POWERSHELL_COMMAND'); \
    [Environment]::SetEnvironmentVariable('ALTER_ZERO_POWERSHELL_COMMAND',$null); \
    . ([scriptblock]::Create([string]$script)); \
    if ($null -ne $LASTEXITCODE) { exit $LASTEXITCODE }";

pub(super) fn spawn_shell(
    shell: &Path,
    script: &str,
    configure: impl Fn(&mut Command),
) -> io::Result<ShellChild> {
    spawn_program_with(
        shell,
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-OutputFormat",
            "Text",
            "-Command",
            BOOTSTRAP,
        ],
        |command| {
            configure(command);
            command.env(COMMAND_ENV, script);
        },
    )
}
