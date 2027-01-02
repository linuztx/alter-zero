//! Each problem in words (`docs/screen/warnings.md` *What it catches*): what
//! the boundary read — a file that won't parse, an MCP server's state, a
//! write that failed — as the [`Warning`] that says it.
//!
//! A title is what is wrong in a few words, and the tail is what the cell
//! adds to it on one row: what it costs (`, so your hooks are off`) where
//! the title names the cause, the reason (`: not found`) where it names the
//! effect. The detail is whole sentences ending on what to do, and never
//! promises more than happens: a file read once at startup says to restart.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

use super::{Fix, Severity, Warning};
use crate::APP_NAME;
use crate::checkpoint::CheckpointRefusal;
use crate::frontmatter::FileError;
use crate::llm::Settings;
use crate::mcp::{McpAuthState, McpServerSnapshot, McpServerStatus};
use crate::permission::PermissionsFile;
use crate::project_doc::DocOverrun;
use crate::settings::SettingsFile;
use crate::ui::display_cwd;

/// Why a file of the user's is no use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileFault {
    /// It is there and couldn't be read.
    Unreadable(String),
    /// It was read and isn't what it should be.
    Malformed(String),
}

impl FileFault {
    const fn said(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => "can't be read",
            Self::Malformed(_) => "doesn't parse",
        }
    }

    fn reason(&self) -> String {
        match self {
            Self::Unreadable(why) | Self::Malformed(why) => one_line(why),
        }
    }
}

/// The files the app writes its own choices to. Each is read as its
/// defaults when it is no use, and then written over whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFile {
    /// `config.json`: the `/model` selections.
    Selection,
    /// `settings.json`: the `/settings` rows.
    Settings,
    /// `permissions.json`: the modes and what was always allowed.
    Permissions,
}

/// What a definition file would have been.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loaded {
    /// A `SKILL.md`, in a directory of the skill's name.
    Skill,
    /// An `agents/*.md`, named for its agent type.
    Agent,
}

/// Why the chosen model can't answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoModel {
    /// Its provider has no key, which this variable would hold.
    Key(String),
    /// Its provider is a subscription, and signed out.
    SignIn,
    /// Nothing defines its provider.
    Provider,
    /// Its provider has what it needs by now, and the model is yet to be
    /// chosen on it.
    Unchosen,
}

/// A startup file that is no use, in the one shape they share.
fn file_warning(
    path: &Path,
    home: Option<&Path>,
    fault: &FileFault,
    tail: &str,
    cost: &str,
) -> Warning {
    Warning {
        severity: Severity::Broken,
        title: format!("{} {}", file_name(path), fault.said()),
        tail: tail.to_string(),
        detail: format!(
            "{}: {}. {cost} Fix the file, then restart {APP_NAME}.",
            display_cwd(path, home),
            fault.reason()
        ),
        fix: copy(path),
    }
}

/// The user's `hooks.json`, which took every hook of theirs with it.
#[must_use]
pub fn hooks_warning(path: &Path, home: Option<&Path>, fault: &FileFault) -> Warning {
    file_warning(
        path,
        home,
        fault,
        ", so your hooks are off",
        "None of its hooks run in this session.",
    )
}

/// The project's `hooks.json`, told apart from the user's own.
#[must_use]
pub fn project_hooks_warning(path: &Path, home: Option<&Path>, fault: &FileFault) -> Warning {
    let warning = file_warning(
        path,
        home,
        fault,
        ", so its hooks are off",
        "None of its hooks run in this session.",
    );
    Warning {
        title: format!("The project's {}", warning.title),
        ..warning
    }
}

/// `trust.json`, which fails closed.
#[must_use]
pub fn trust_warning(path: &Path, home: Option<&Path>, fault: &FileFault) -> Warning {
    file_warning(
        path,
        home,
        fault,
        ", so nothing in it is trusted",
        "The hooks and servers you trusted there are off unless you allow them again.",
    )
}

/// `secrets.json`, whose placeholders then reach a tool as they are — or,
/// with `kept`, whose secrets the session had read before it broke and goes
/// on with. `/secrets` reads it again, so this one needs no restart.
#[must_use]
pub fn secrets_warning(path: &Path, home: Option<&Path>, fault: &FileFault, kept: bool) -> Warning {
    let (tail, cost) = if kept {
        (
            ", so the secrets read before it broke are in use",
            "What has changed in it since isn't.",
        )
    } else {
        (
            ", so there are no secrets to fill in",
            "A command that names a secret gets its placeholder instead.",
        )
    };
    Warning {
        detail: format!(
            "{}: {}. {cost} Fix the file, then open /secrets.",
            display_cwd(path, home),
            fault.reason()
        ),
        ..file_warning(path, home, fault, tail, "")
    }
}

impl ConfigFile {
    /// What is wrong with the file's `text`, as its own reader has it: one
    /// wrong value is enough for it to take the whole file for an empty one,
    /// and it says nothing. A blank file is an empty one.
    #[must_use]
    pub fn problem(self, text: &str) -> Option<String> {
        if text.trim().is_empty() {
            return None;
        }
        match self {
            Self::Selection => json_problem::<Settings>(text),
            Self::Settings => json_problem::<SettingsFile>(text),
            Self::Permissions => json_problem::<PermissionsFile>(text),
        }
    }
}

/// Why `text` isn't a `T`.
fn json_problem<T: DeserializeOwned>(text: &str) -> Option<String> {
    serde_json::from_str::<T>(text)
        .err()
        .map(|error| error.to_string())
}

/// A startup file that was no use and has been put right since: it is read
/// at a launch alone, so this session goes on without it.
#[must_use]
pub fn restart_warning(path: &Path, home: Option<&Path>) -> Warning {
    Warning {
        severity: Severity::Attention,
        title: format!("{} is fixed, but not in use yet", file_name(path)),
        tail: String::new(),
        detail: format!(
            "{} is read only when {APP_NAME} starts. Restart it to use the file.",
            display_cwd(path, home)
        ),
        fix: Fix::Read,
    }
}

/// A file of the app's own choices, read as its defaults — and written over
/// with them by the next change, which is why it can't wait.
#[must_use]
pub fn config_warning(
    file: ConfigFile,
    path: &Path,
    home: Option<&Path>,
    fault: &FileFault,
) -> Warning {
    let (tail, cost) = match file {
        ConfigFile::Selection => (
            ", so your saved model is forgotten",
            "Choosing a model here writes over the file.",
        ),
        ConfigFile::Settings => (
            ", so your settings are at their defaults",
            "Changing a setting here writes over the file.",
        ),
        ConfigFile::Permissions => (
            ", so what you allowed is asked again",
            "Changing the permission mode or always allowing a command here writes over the file.",
        ),
    };
    file_warning(path, home, fault, tail, cost)
}

/// What is wrong with each MCP server now. One that is off by the user's
/// choice, waiting for the startup review, or connected raises nothing.
///
/// `open` is what was last said of them: a server being connected again
/// keeps its warning until it answers, so a reconnect that fails as the last
/// one did is neither fixed for a moment nor announced twice.
#[must_use]
pub fn mcp_warnings(servers: &[McpServerSnapshot], open: &[&Warning]) -> Vec<Warning> {
    servers
        .iter()
        .filter_map(|server| match &server.status {
            McpServerStatus::Pending => open
                .iter()
                .find(|warning| warning.fix == Fix::Mcp(server.name.clone()))
                .map(|&warning| warning.clone()),
            McpServerStatus::NeedsAuth => Some(sign_in_warning(server)),
            McpServerStatus::Failed(reason) => Some(failed_warning(server, reason)),
            McpServerStatus::Connected => unlisted_warning(server),
            McpServerStatus::Disabled | McpServerStatus::AwaitingReview | McpServerStatus::Off => {
                None
            }
        })
        .collect()
}

/// `Its 12 tools are off`, by what the server had listed before it went.
fn tools_off(server: &McpServerSnapshot) -> String {
    match server.tools.len() {
        0 => "Its tools are off".to_string(),
        1 => "Its tool is off".to_string(),
        n => format!("Its {n} tools are off"),
    }
}

/// A server that won't talk until it knows who is asking.
fn sign_in_warning(server: &McpServerSnapshot) -> Warning {
    let (name, off) = (&server.name, tools_off(server));
    let (title, detail) = match server.auth {
        Some(McpAuthState::Expired) => (
            format!("{name}'s sign-in expired"),
            format!("{off} until you sign in again."),
        ),
        // The entry's own header was refused: there is no sign-in to run.
        Some(McpAuthState::Header) => (
            format!("{name} refused its Authorization header"),
            format!("{off}. Change the header in {}.", server.config_path),
        ),
        _ => (
            format!("{name} needs a sign-in"),
            format!("{off} until you sign in."),
        ),
    };
    Warning {
        severity: Severity::Attention,
        title,
        tail: String::new(),
        detail,
        fix: Fix::Mcp(name.clone()),
    }
}

/// A server that isn't there: it never started, never answered, or dropped.
fn failed_warning(server: &McpServerSnapshot, reason: &str) -> Warning {
    let reason = one_line(reason);
    let title = if server.config.is_remote() {
        format!("{} failed to connect", server.name)
    } else {
        format!("{} failed to start", server.name)
    };
    // The title has said that much: `could not start `npx`: not found`.
    let short = reason
        .strip_prefix("could not start `")
        .and_then(|rest| rest.split_once("`: "))
        .map(|(command, why)| format!("`{command}` {why}"))
        .unwrap_or(reason);
    Warning {
        severity: Severity::Broken,
        title,
        detail: format!(
            "{}. {}. Fix that, then reconnect it.",
            sentence(&short),
            tools_off(server)
        ),
        tail: format!(": {short}"),
        fix: Fix::Mcp(server.name.clone()),
    }
}

/// A connected server that couldn't say what it has to offer.
fn unlisted_warning(server: &McpServerSnapshot) -> Option<Warning> {
    let lists = [
        ("prompts", &server.prompts_error),
        ("resources", &server.resources_error),
        ("skills", &server.skills_error),
    ];
    let missing: Vec<(&str, &String)> = lists
        .into_iter()
        .filter_map(|(what, error)| error.as_ref().map(|error| (what, error)))
        .collect();
    let (_, reason) = missing.first()?;
    let reason = one_line(reason);
    let what = match missing.as_slice() {
        [(one, _)] => (*one).to_string(),
        [(one, _), (two, _)] => format!("{one} and {two}"),
        _ => "prompts, resources and skills".to_string(),
    };
    Some(Warning {
        severity: Severity::Attention,
        title: format!("{} couldn't list its {what}", server.name),
        detail: format!(
            "{}. It is connected and its tools work. Reconnect it to ask again.",
            sentence(&reason)
        ),
        tail: format!(": {reason}"),
        fix: Fix::Mcp(server.name.clone()),
    })
}

/// What is wrong in the `mcp.json` files. The project's is read at a launch.
#[must_use]
pub fn mcp_config_warnings(issues: &[String], home: Option<&Path>) -> Vec<Warning> {
    file_problems(
        issues,
        home,
        &format!("A server it gets wrong is not started. Fix the file, then restart {APP_NAME}."),
    )
}

/// What a read of `providers.toml` did about a problem, as its reader ends
/// the row on it. It turns on what the session had by then, so the same
/// problem ends otherwise at a launch and when `/login` reads the file again.
const PROVIDER_FATES: [&str; 5] = [
    " — skipped",
    " — kept the built-in",
    " — kept the one in use",
    " — using the built-in providers",
    " — keeping the providers already loaded",
];

/// What is wrong in `providers.toml`, which `/login` and `/model` read again
/// each time they open.
#[must_use]
pub fn provider_warnings(issues: &[String], home: Option<&Path>) -> Vec<Warning> {
    let mut warnings = file_problems(
        issues,
        home,
        "What is wrong in it isn't used. Fix the file, then open /login or /model to read it \
         again.",
    );
    // The detail keeps it. The row is what tells one problem from another
    // (`Warnings::set`), so it can't change with who read the file.
    for warning in &mut warnings {
        for fate in PROVIDER_FATES {
            if let Some(problem) = warning.tail.strip_suffix(fate) {
                warning.tail.truncate(problem.len());
            }
        }
    }
    warnings
}

/// The problems a config reader found, each led by its file
/// (`~/.alter-zero/mcp.json: …`), as one warning a file: `rest` is what
/// becomes of what was wrong, and what to do.
fn file_problems(issues: &[String], home: Option<&Path>, rest: &str) -> Vec<Warning> {
    let mut files: Vec<(&str, Vec<String>)> = Vec::new();
    for issue in issues {
        let (file, problem) = issue.split_once(": ").unwrap_or(("", issue));
        let problem = one_line(problem);
        match files.iter_mut().find(|(known, _)| *known == file) {
            Some((_, problems)) => problems.push(problem),
            None => files.push((file, vec![problem])),
        }
    }
    let warnings = files
        .into_iter()
        .map(|(file, problems)| {
            let path = expanded(file, home);
            let (title, tail) = match problems.as_slice() {
                [one] => (
                    format!("{} has a problem", file_name(&path)),
                    format!(": {one}"),
                ),
                many => (
                    format!("{} has {} problems", file_name(&path), many.len()),
                    String::new(),
                ),
            };
            Warning {
                severity: Severity::Broken,
                title,
                tail,
                detail: format!("{file}: {}. {rest}", problems.join(". ")),
                fix: copy(&path),
            }
        })
        .collect();
    told_apart(warnings, home)
}

/// Two files of one name say which folder each is in: the same words twice
/// would leave the user to find out.
fn told_apart(mut warnings: Vec<Warning>, home: Option<&Path>) -> Vec<Warning> {
    let titles: Vec<String> = warnings.iter().map(|one| one.title.clone()).collect();
    for warning in &mut warnings {
        let twice = titles
            .iter()
            .filter(|title| **title == warning.title)
            .count()
            > 1;
        if let (true, Fix::Copy(path)) = (twice, &warning.fix)
            && let Some(folder) = Path::new(path).parent()
        {
            warning.title = format!("{} ({})", warning.title, display_cwd(folder, home));
        }
    }
    warnings
}

/// The skills or agent types whose file was refused. Both are looked for
/// again each turn.
#[must_use]
pub fn load_warnings(what: Loaded, errors: &[FileError], home: Option<&Path>) -> Vec<Warning> {
    let warnings = errors
        .iter()
        .map(|error| {
            let (noun, named_for) = match what {
                Loaded::Skill => ("Skill", error.path.parent().and_then(Path::file_name)),
                Loaded::Agent => ("Agent", error.path.file_stem()),
            };
            let name = named_for.map_or_else(
                || file_name(&error.path),
                |name| name.to_string_lossy().into_owned(),
            );
            let reason = one_line(&error.message);
            Warning {
                severity: Severity::Attention,
                title: format!("{noun} {name} isn't loaded"),
                detail: format!(
                    "{}: {reason}. Fix the file and it loads with your next message.",
                    display_cwd(&error.path, home)
                ),
                tail: format!(": {reason}"),
                fix: copy(&error.path),
            }
        })
        .collect();
    told_apart(warnings, home)
}

/// The skills and agent types the app ships that this launch couldn't write
/// where the user's own are kept (`docs/extensions/builtin-updates.md`).
#[must_use]
pub fn builtins_warning(errors: &[FileError], home: Option<&Path>) -> Option<Warning> {
    let first = errors.first()?;
    let reason = one_line(&first.message);
    let more = match errors.len() - 1 {
        0 => String::new(),
        1 => ", and 1 more file".to_string(),
        more => format!(", and {more} more files"),
    };
    Some(Warning {
        severity: Severity::Attention,
        title: "The built-in skills and agents couldn't be updated".to_string(),
        detail: format!(
            "{}: {reason}{more}. One may be missing or out of date. Fix that, then restart \
             {APP_NAME}.",
            display_cwd(&first.path, home)
        ),
        tail: format!(": {reason}"),
        fix: copy(&first.path),
    })
}

/// The enabled plugins that couldn't be read: `{id}: {reason}` each, or the
/// one reason the list of them couldn't.
#[must_use]
pub fn plugin_warnings(errors: &[String]) -> Vec<Warning> {
    errors
        .iter()
        .map(|error| {
            let error = one_line(error);
            // A plugin is `name@marketplace`; what isn't led by one is about
            // the record of them all, led by its path.
            let plugin = error
                .split_once(": ")
                .filter(|(id, _)| id.contains('@') && !id.contains(std::path::is_separator));
            let (title, reason) = match plugin {
                Some((id, reason)) => (format!("Plugin {id} isn't loaded"), reason.to_string()),
                None => ("No plugin is loaded".to_string(), error.clone()),
            };
            Warning {
                severity: Severity::Attention,
                title,
                detail: format!(
                    "{}. What it adds is missing from this session.",
                    sentence(&reason)
                ),
                tail: format!(": {reason}"),
                fix: Fix::Plugins,
            }
        })
        .collect()
}

/// The model the session was meant to run can't answer, so the offline demo
/// does.
#[must_use]
pub fn model_warning(provider: &str, model: &str, why: &NoModel) -> Warning {
    // As `/model`'s tags and the footer spell it.
    let provider = provider.replace('_', "-");
    let demo = "Until then replies are scripted, not a model's.";
    let (title, detail, fix) = match why {
        NoModel::Key(variable) => (
            format!("{model} has no API key"),
            format!(
                "Its provider, {provider}, reads one from {variable}. Add it in /login. {demo}"
            ),
            Fix::Login,
        ),
        NoModel::SignIn => (
            format!("{model} needs a sign-in"),
            format!("Its provider, {provider}, is signed out. Sign in from /login. {demo}"),
            Fix::Login,
        ),
        NoModel::Provider => (
            format!("{provider} is not a known provider"),
            format!("The saved model, {model}, runs on it. Choose another in /model. {demo}"),
            Fix::Model,
        ),
        NoModel::Unchosen => (
            format!("{model} isn't in use yet"),
            format!("Its provider, {provider}, is ready. Choose the model in /model. {demo}"),
            Fix::Model,
        ),
    };
    Warning {
        severity: Severity::Broken,
        title,
        tail: ", so the offline demo answers".to_string(),
        detail,
        fix,
    }
}

/// The conversation's file can't be written, so a quit would lose it.
#[must_use]
pub fn recording_warning(folder: &Path, home: Option<&Path>, reason: &str) -> Warning {
    let reason = without_errno(&one_line(reason));
    Warning {
        severity: Severity::Broken,
        title: "This conversation isn't being saved".to_string(),
        detail: format!(
            "{}: {reason}. /resume won't have it after you quit. The whole of it is written as \
             soon as that works again.",
            display_cwd(folder, home)
        ),
        tail: format!(": {reason}"),
        fix: copy(folder),
    }
}

/// The project's guides come to more than is read of them.
#[must_use]
pub fn doc_budget_warning(over: &DocOverrun, home: Option<&Path>) -> Warning {
    let (what, their) = if over.files == 1 {
        (format!("{} is", file_name(&over.path)), "its")
    } else {
        ("The AGENTS.md files are".to_string(), "their")
    };
    let limit = kib(over.limit as u64);
    Warning {
        severity: Severity::Attention,
        title: format!("{what} over {limit}"),
        tail: format!(", so {their} end isn't read"),
        detail: format!(
            "{} is cut short: the model reads the first {limit} of {}. Shorten it, or raise \
             ALTER_ZERO_PROJECT_DOC_MAX_BYTES.",
            display_cwd(&over.path, home),
            kib(over.total)
        ),
        fix: copy(&over.path),
    }
}

/// Checkpoints turned themselves off over the project's size, which the
/// user can do something about. Where the app was started is not such a
/// thing: the home directory is no project, and the toast that says so once
/// is enough (`docs/sessions/checkpoint.md`).
#[must_use]
pub fn checkpoints_warning(refusal: &CheckpointRefusal) -> Option<Warning> {
    let fix = match refusal {
        CheckpointRefusal::TooLarge { .. } => {
            "List what it needn't keep in .gitignore, or raise ALTER_ZERO_CHECKPOINT_MAX_FILES \
             and ALTER_ZERO_CHECKPOINT_MAX_BYTES"
        }
        CheckpointRefusal::TooSlow => "List what it needn't keep in .gitignore",
        CheckpointRefusal::FilesystemRoot
        | CheckpointRefusal::HomeDirectory
        | CheckpointRefusal::StateDirectory
        | CheckpointRefusal::SharedDirectory
        | CheckpointRefusal::SystemDirectory => return None,
    };
    let reason = refusal.reason();
    Some(Warning {
        severity: Severity::Attention,
        title: "Checkpoints are off".to_string(),
        detail: format!(
            "{}. Going back to an earlier message leaves the files as they are. {fix}, then \
             restart {APP_NAME}; ALTER_ZERO_CHECKPOINTS=0 does without them quietly.",
            sentence(&reason)
        ),
        tail: format!(": {reason}"),
        fix: Fix::Read,
    })
}

fn copy(path: &Path) -> Fix {
    Fix::Copy(path.display().to_string())
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A path shown from `~` as the one it stands for.
fn expanded(shown: &str, home: Option<&Path>) -> PathBuf {
    shown
        .strip_prefix('~')
        .and_then(|rest| rest.strip_prefix(std::path::is_separator))
        .zip(home)
        .map_or_else(|| PathBuf::from(shown), |(rest, home)| home.join(rest))
}

/// An error's text on one row, without the period a sentence around it
/// brings.
fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    without_errno(line.trim_end_matches('.'))
}

/// `No space left on device (os error 28)` without its number, which is for
/// a log.
fn without_errno(text: &str) -> String {
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_string(),
        _ => text.to_string(),
    }
}

/// `text` with its first letter capital, where it starts on a word: a
/// command's or a path's own spelling stays.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {
            format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
        }
        _ => text.to_string(),
    }
}

/// A byte count as the budget is written: `32 KiB`, or the bytes where it is
/// no whole number of them.
fn kib(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else {
        format!("{} KiB", bytes.div_ceil(1024))
    }
}
