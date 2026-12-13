//! Resolving the process arguments before the TUI exists (`docs/cli/cli.md`).
//!
//! `--continue` and `--resume {id}` name a conversation to reopen, so they are
//! resolved **here, in cooked mode**: [`resolve_cli`] reads and parses the
//! rollout file itself and hands the loop a [`Startup`] directive that cannot
//! fail. That ordering is the whole point — a bad id, an unreadable file or a
//! `--help` prints to normal stdout/stderr and exits, with no terminal to
//! restore and no TUI flash. The `[PROMPT]` positional rides the directive
//! untouched; the session it goes into is decided here, the turn it starts
//! belongs to `bootstrap` (`Session::submit_startup_prompt`). The system
//! prompt flags' files are read here too, after `-C`, so a bad path is one
//! line and exit 1 before anything starts (`docs/context/system-prompt.md`).
//!
//! The argument grammar, the help pages and the colour rule are the pure
//! `cli` module's; this is the resolution (which file, does it parse), the
//! one impure half of the colour decision (is the stream a terminal), and
//! the printing.

use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

use alter_zero::app::OPEN_ELSEWHERE_TITLE;
use alter_zero::cli::{self, Cli, HelpPage, HelpStyle, SessionArgs, SessionStart, SystemText};
use alter_zero::headless;
use alter_zero::session::{self, Rollout};

use super::resume::{Titles, find_session_by_id, list_sessions, sessions_root};
use super::session_lock::{self, OpenElsewhere, SessionLock};

/// What [`resolve_cli`] hands `run` (`docs/cli/cli.md`): the session to open —
/// or `None` for a fresh one — and the `[PROMPT]` to send into it as its
/// first turn, if one was given.
pub(crate) struct Startup {
    pub(crate) session: Option<StartupSession>,
    pub(crate) prompt: Option<String>,
    /// `--permission-mode`: the run's permission seed, in either kind of run.
    pub(crate) permission_mode: Option<alter_zero::permission::PermissionMode>,
    /// `-p`: run headless, reporting this way (`docs/cli/headless.md`) — the
    /// prompt above then already holds what stdin added. `None` is the TUI.
    pub(crate) print: Option<alter_zero::cli::PrintOptions>,
    /// The system prompt flags' texts, files already read
    /// (`docs/context/system-prompt.md`).
    pub(crate) system_prompt: SystemPromptFlags,
}

/// What the run says about its system prompt (`docs/context/system-prompt.md`):
/// the persona to use in place of the built-in one, and the text to add
/// after it — each the flag's text, or its file's, read by [`prepare`].
#[derive(Debug, Clone, Default)]
pub(crate) struct SystemPromptFlags {
    pub(crate) replace: Option<String>,
    pub(crate) append: Option<String>,
}

/// The `--continue`/`--resume` directive — the session to install before the
/// first frame, or the `/resume` picker as the first screen.
pub(crate) enum StartupSession {
    /// `--continue` / `--resume {id}`: the chosen rollout, read + parsed in
    /// `main` (fail-fast), so the in-TUI path cannot fail. Boxed — the
    /// payload dwarfs `Picker` (clippy's large-enum-variant).
    Load(Box<LoadedSession>),
    /// Bare `--resume`: boot into the `/resume` session picker.
    Picker,
}

/// A rollout file read + parsed ahead of the TUI, in the one pass the
/// picker's `ResumeSession` arm reads it in too: the transcript, the recorded
/// checkpoints, usage and model, and the torn-tail flag — never the file's
/// text, which nothing after the read needs (`docs/performance/memory.md`).
pub(crate) struct LoadedSession {
    pub(crate) path: PathBuf,
    pub(crate) rollout: Rollout,
    /// The conversation's lock, taken before the file was read
    /// (`docs/sessions/session-lock.md`): this process's to extend from here
    /// on — or, `Err`, another alter-zero's, and the TUI shows it read-only.
    pub(crate) lock: Result<Option<SessionLock>, OpenElsewhere>,
}

/// Parse the process arguments and resolve them to a [`Startup`] directive
/// (`docs/cli/cli.md`). `Err(code)` means "exit now with this status": usage
/// errors are 2 (the clap-shaped `error:` trailer on stderr), resolution
/// failures — nothing to continue, an unknown id, an unreadable file — are
/// 1, and `--help` / `--version` exit 0 after printing. All printing happens
/// here; the TUI never starts on an error path.
pub(crate) fn resolve_cli() -> Result<Startup, i32> {
    let parsed = cli::parse(std::env::args().skip(1)).map_err(|message| {
        // An `mcp` grammar error gets the subcommand's own usage block
        // (`mcp` only ever routes as the first argument).
        let page = match std::env::args().nth(1).as_deref() {
            Some("mcp") => HelpPage::Mcp,
            // …and a `plugin` one the plugin page's (docs/extensions/plugins.md).
            Some("plugin") => HelpPage::Plugin,
            _ => HelpPage::Main,
        };
        let style = help_style(std::io::stderr().is_terminal());
        eprintln!("{}", cli::usage_error(page, &message, style, &bin_name()));
        2
    })?;
    match parsed {
        Cli::Help => {
            println!("{}", cli::help(HelpPage::Main, stdout_style(), &bin_name()));
            Err(0)
        }
        // The mcp subcommand family (docs/cli/mcp-cli.md): does its file work
        // and exits — success rides the same Err(0) channel --help uses.
        Cli::Mcp(cmd) => Err(super::mcp_cli::run(&cmd)),
        // The plugin subcommand family (docs/extensions/plugins.md *From a shell*),
        // the same print-and-exit path.
        Cli::Plugin(cmd) => Err(super::plugin_cli::run(&cmd)),
        // `alter-zero update` (docs/distribution/update.md): the same print-and-exit path.
        Cli::Update => Err(super::update_cli::run()),
        Cli::Version => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            Err(0)
        }
        Cli::Session(SessionArgs {
            start,
            prompt,
            cwd,
            permission_mode,
            print,
            system_prompt,
            append_system_prompt,
        }) => {
            let began = Instant::now();
            let flags = (system_prompt, append_system_prompt);
            let prepared =
                prepare(start, prompt, cwd, flags, print.is_some()).map_err(|halt| match halt {
                    Halt::Usage(message) => {
                        let style = help_style(std::io::stderr().is_terminal());
                        eprintln!(
                            "{}",
                            cli::usage_error(HelpPage::Main, message, style, &bin_name())
                        );
                        2
                    }
                    Halt::Failed(message) => {
                        match print {
                            // A headless run's failure is its result too: a
                            // script reading JSON meets an error object.
                            Some(options) => super::headless::write(&headless::not_started(
                                options.output_format,
                                &message,
                                began.elapsed(),
                            )),
                            None => eprintln!("{message}"),
                        }
                        1
                    }
                })?;
            Ok(Startup {
                session: prepared.session,
                prompt: prepared.prompt,
                permission_mode,
                print,
                system_prompt: prepared.system_prompt,
            })
        }
    }
}

/// Why a launch stops before it starts — said once, by [`resolve_cli`].
pub(crate) enum Halt {
    /// Nothing sound to run: the usage block, exit 2.
    Usage(&'static str),
    /// Something to say about it, exit 1 — for a headless run in the form
    /// its output format promises.
    Failed(String),
}

/// What [`prepare`] resolved.
struct Prepared {
    session: Option<StartupSession>,
    prompt: Option<String>,
    system_prompt: SystemPromptFlags,
}

/// The process's working directory when it is not `launch_dir`, where the
/// launching shell stands: after `-C` or a `/worktree` switch. The commands
/// that bring a session back, the exit hint's and herdr's, start there, since
/// `--resume` resumes where it is run (`docs/sessions/worktree.md`).
pub(crate) fn dir_if_moved(launch_dir: Option<&Path>) -> Option<PathBuf> {
    std::env::current_dir()
        .ok()
        .filter(|dir| Some(dir.as_path()) != launch_dir)
}

/// The working directory, the system prompt flags' texts, the conversation
/// and — for a headless run — the prompt, resolved in that order, in cooked
/// mode, before anything starts.
fn prepare(
    start: SessionStart,
    prompt: Option<String>,
    cwd: Option<PathBuf>,
    (replace, append): (Option<SystemText>, Option<SystemText>),
    headless: bool,
) -> Result<Prepared, Halt> {
    // `-C` first: everything after reads the working directory —
    // `--continue` looks for the newest conversation *there*.
    if let Some(dir) = cwd
        && let Err(err) = std::env::set_current_dir(&dir)
    {
        return Err(Halt::Failed(format!(
            "Cannot run in {}: {err}",
            dir.display()
        )));
    }
    // …and a relative `ALTER_ZERO_*_DIR` or `_FILE` path is read from here
    // for the whole run, so a `/worktree` switch, which moves the working
    // directory, leaves the config home, the conversations and the rest
    // where they were (docs/sessions/worktree.md).
    if let Ok(dir) = std::env::current_dir() {
        alter_zero::env_paths::anchor(dir);
    }
    // After `-C`, so a relative path is read where the run happens.
    let system_prompt = SystemPromptFlags {
        replace: system_text(replace, "--system-prompt-file").map_err(Halt::Failed)?,
        append: system_text(append, "--append-system-prompt-file").map_err(Halt::Failed)?,
    };
    let session = resolve_session(start, headless).map_err(Halt::Failed)?;
    // A headless run reads its prompt now, before anything else starts: an
    // argument, stdin, or both (docs/cli/headless.md).
    let prompt = if headless {
        Some(super::headless::read_prompt(prompt.as_deref())?)
    } else {
        prompt
    };
    Ok(Prepared {
        session,
        prompt,
        system_prompt,
    })
}

/// One system prompt flag's text: given inline, or its file read — at most
/// one byte past the cap, which is enough to know it is over and is what
/// keeps `/dev/zero` from filling memory (`docs/context/system-prompt.md`). `flag`
/// names the file flag of this slot in the failure.
fn system_text(text: Option<SystemText>, flag: &str) -> Result<Option<String>, String> {
    let path = match text {
        None => return Ok(None),
        Some(SystemText::Inline(text)) => return Ok(Some(text)),
        Some(SystemText::File(path)) => path,
    };
    let unreadable =
        |err: std::io::Error| cli::system_prompt_file_unreadable(flag, &path, &err.to_string());
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .map_err(unreadable)?
        .take(cli::SYSTEM_PROMPT_FILE_MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    cli::system_prompt_file_text(flag, &path, bytes).map(Some)
}

/// The style for a page written to a stream: the app's colour when the
/// stream is a terminal and the environment allows it, plain text otherwise
/// — a pipe, a log file, `NO_COLOR`, `TERM=dumb` (`docs/cli/cli.md`).
pub(crate) fn help_style(is_terminal: bool) -> HelpStyle {
    let no_color = std::env::var("NO_COLOR").ok();
    let term = std::env::var("TERM").ok();
    if is_terminal && cli::colour_enabled(no_color.as_deref(), term.as_deref()) {
        HelpStyle::Ansi
    } else {
        HelpStyle::Plain
    }
}

/// [`help_style`] for stdout — the `--help` pages' stream.
pub(crate) fn stdout_style() -> HelpStyle {
    help_style(std::io::stdout().is_terminal())
}

/// The command as the user ran it — `az`, `alter-zero`, a renamed copy:
/// [`cli::bin_name`] of `argv[0]` — for the `--help` pages, the usage errors
/// and every line that tells the user what to type next (`docs/cli/cli.md`
/// *The program's name*). An `argv[0]` that is not Unicode names nothing,
/// so the canonical name stands in.
pub(crate) fn bin_name() -> String {
    let arg0 = std::env::args_os().next();
    cli::bin_name(arg0.as_deref().and_then(std::ffi::OsStr::to_str))
}

/// Resolve a session flag to the directive: `None` for a fresh session, the
/// picker for a bare `--resume`, else the rollout file — found, taken and
/// parsed here, failing fast on stderr with exit 1. `headless` refuses a
/// conversation another alter-zero holds ([`load_session`]).
fn resolve_session(start: SessionStart, headless: bool) -> Result<Option<StartupSession>, String> {
    match start {
        SessionStart::Fresh => Ok(None),
        SessionStart::Resume(None) => Ok(Some(StartupSession::Picker)),
        SessionStart::Resume(Some(id)) => {
            let path = find_session_by_id(sessions_root().as_deref(), &id)?;
            load_session(path, headless).map(Some)
        }
        SessionStart::Continue => {
            // The newest session recorded in THIS directory — the picker's
            // Cwd-filter rule: the meta line's verbatim `Path::display`
            // string. The listing's eligibility applies too, so a session
            // never typed into doesn't continue; its heads alone, since no
            // row is shown to go by a title.
            let cwd = std::env::current_dir().unwrap_or_default();
            let root = sessions_root();
            let sessions = list_sessions(root.as_deref(), None, Titles::Skip);
            match session::latest_for_cwd(&sessions, &cwd.display().to_string()) {
                Some(path) => load_session(path.to_path_buf(), headless).map(Some),
                None => Err(format!(
                    "No conversation found to continue in {}",
                    cwd.display()
                )),
            }
        }
    }
}

/// Take the conversation at `path`, then read it, for
/// [`StartupSession::Load`] — the lock first, so what is read is what this
/// process will extend (`docs/sessions/session-lock.md`). Held elsewhere, the
/// TUI shows it read-only, while a headless run, with no one to press R,
/// refuses it before reading a line (`docs/cli/headless.md`).
fn load_session(path: PathBuf, headless: bool) -> Result<StartupSession, String> {
    take_session(path, headless).map(|loaded| StartupSession::Load(Box::new(loaded)))
}

/// [`load_session`]'s lock and read, for whoever opens a conversation
/// before its session exists: the launch, a `/worktree` switch that
/// resumes the conversation recorded in another checkout
/// (`docs/sessions/worktree.md`), and a conversation opened beside the one
/// on screen, which refuses one held elsewhere as `headless` does
/// (`docs/sessions/background-conversations.md`).
pub(crate) fn take_session(path: PathBuf, headless: bool) -> Result<LoadedSession, String> {
    let lock = session_lock::acquire(&path);
    if headless && lock.is_err() {
        return Err(open_elsewhere_refusal(&path));
    }
    let rollout = load_rollout(&path)?;
    Ok(LoadedSession {
        path,
        rollout,
        lock,
    })
}

/// What a headless run says of the conversation at `path` that another
/// alter-zero holds. Nothing of the file is read, so the conversation is named
/// by the id in its file name (the one `--resume` takes, and the holder's
/// exit hint prints), through a symlink as the lock is found
/// ([`session_lock::rollout_file`]).
fn open_elsewhere_refusal(path: &Path) -> String {
    match session_lock::rollout_file(path)
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(session::rollout_file_id)
    {
        Some(id) => {
            format!("{OPEN_ELSEWHERE_TITLE} (session {id}). Close it there and try again.")
        }
        None => format!("{OPEN_ELSEWHERE_TITLE}. Close it there and try again."),
    }
}

/// Read + parse one rollout file, failing fast with what went wrong — the
/// CLI twin of the picker arm's read, run before the terminal boots so an
/// error never flashes a TUI. One pass a line at a time
/// ([`session::parse_rollout`]): an unreadable file, or one that isn't UTF-8,
/// fails with the error reading it whole into a string gave.
fn load_rollout(path: &Path) -> Result<Rollout, String> {
    let unreadable =
        |err: std::io::Error| format!("Failed to read session file {}: {err}", path.display());
    let file = std::fs::File::open(path).map_err(unreadable)?;
    session::parse_rollout(std::io::BufReader::new(file))
        .map_err(unreadable)?
        .ok_or_else(|| format!("Not a session file: {}", path.display()))
}
