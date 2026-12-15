//! The `hooks.json` file format and handler selection (`docs/extensions/hooks.md`).
//!
//! The shape is event → matcher groups → handlers, verbatim from both
//! references:
//!
//! ```json
//! { "hooks": { "PreToolUse": [ { "matcher": "bash|write",
//!     "hooks": [ { "type": "command", "command": "./guard.sh", "timeout": 60 } ] } ] } }
//! ```
//!
//! Two parse postures, deliberately different:
//!
//! - A **handler type we don't implement** (`mcp_tool`, `prompt`, `agent`) and
//!   an **event we don't model** are tolerated: they load and are skipped with
//!   a warning. codex parses those handler types and implements none of them
//!   either, and Claude Code has twenty-seven events to our eleven, so a
//!   config shared between tools must not be an error here.
//! - A **malformed file** is an error, not an empty config. Silently reading a
//!   typo'd `hooks.json` as "no hooks" is how a user comes to believe a guard
//!   is running when it is not.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::event::HookEvent;
use super::matcher;

/// A parsed `hooks.json`.
///
/// The events are a map rather than eleven named fields so that a key we
/// don't model round-trips as data instead of failing the parse.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HooksFile {
    /// Free text some configs carry; read and ignored.
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub hooks: BTreeMap<String, Vec<MatcherGroup>>,
}

/// One `{ "matcher": …, "hooks": [ … ] }` entry under an event.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct MatcherGroup {
    /// Absent, empty or `*` matches every query — see [`matcher::matches`].
    #[serde(default)]
    pub matcher: Option<String>,
    #[serde(default)]
    pub hooks: Vec<HookHandler>,
    /// The `hooks.json` this group was read from — never in the file itself:
    /// [`HooksFile::with_source`] stamps it, so a merged config still knows
    /// which file each handler came from.
    #[serde(skip)]
    pub source: Option<PathBuf>,
    /// Variables every handler of this group runs with, beside the project
    /// directory's — never in the file itself: [`HooksFile::with_env`]
    /// stamps them. A plugin's hooks get their plugin's root and data
    /// directory this way (`docs/extensions/plugins.md`) — exported to the process as
    /// Claude Code exports them, beside being substituted into the command
    /// itself ([`HooksFile::with_substitutions`]).
    #[serde(skip)]
    pub env: Vec<(String, String)>,
}

/// One handler inside a group.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookHandler {
    /// `command` is the only kind implemented; the rest parse and are skipped.
    #[serde(rename = "type", default)]
    pub kind: HandlerKind,
    #[serde(default)]
    pub command: Option<String>,
    /// Claude Code's **exec form**: with `args`, `command` is the program
    /// and each argument is one word exactly as written — no shell reads
    /// them — while a path placeholder (`${CLAUDE_PROJECT_DIR}`,
    /// `${CLAUDE_PLUGIN_ROOT}`, …) is still the directory it names.
    /// Without it, `command` is a shell command line.
    #[serde(default)]
    pub args: Option<Vec<String>>,
    /// Seconds. `None` takes [`CommandHook::DEFAULT_TIMEOUT_SECS`].
    #[serde(default)]
    pub timeout: Option<u64>,
    /// Shown while the hook runs. Parsed for compatibility; the live cell
    /// already says what it is waiting for.
    #[serde(default)]
    pub status_message: Option<String>,
    /// Fire-and-forget. Parsed and **ignored** — every v1 hook is synchronous.
    #[serde(rename = "async", default)]
    pub is_async: bool,
    /// Claude Code's permission-rule pre-filter (`"Bash(git *)"`). We don't
    /// evaluate those, and running the handler anyway would run it **wider
    /// than the author scoped it** — so a handler carrying one is skipped
    /// with a warning instead.
    #[serde(rename = "if", default)]
    pub if_condition: Option<String>,
    /// Claude Code's shell choice (`"bash"` / `"powershell"`). Windows runs
    /// only explicitly PowerShell-authored shell commands. Unix keeps `sh`
    /// for its existing handlers. `args` selects the exec form instead.
    #[serde(default)]
    pub shell: Option<String>,
}

/// A handler's `"type"`.
///
/// Hand-written `Deserialize` rather than a derive: serde's `#[serde(other)]`
/// catch-all is only available inside an internally tagged enum, and this one
/// is deserialized straight from a string. Keeping the unknown name lets the
/// skip warning say *which* type it skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HandlerKind {
    /// A shell command: the only kind that runs.
    #[default]
    Command,
    /// Anything else (`mcp_tool`, `prompt`, `agent`) — parsed so a config
    /// shared with another tool loads, then skipped with a warning.
    Other(String),
}

impl<'de> Deserialize<'de> for HandlerKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(if name == "command" {
            Self::Command
        } else {
            Self::Other(name)
        })
    }
}

/// A selected command handler, resolved against its defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandHook {
    /// The command as shown in review and reports. On Windows, the shell
    /// script or executable arguments travel separately to the launcher.
    pub command: String,
    /// The resolved timeout in seconds — never `None`, so the runner has no
    /// default of its own to drift from this one.
    pub timeout_secs: u64,
    pub status_message: Option<String>,
    /// The `hooks.json` it is configured in, when it came from a file.
    pub source: Option<PathBuf>,
    /// Variables it runs with ([`MatcherGroup::env`]).
    pub env: Vec<(String, String)>,
    #[cfg(windows)]
    pub(crate) launch: WindowsHookLaunch,
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WindowsHookLaunch {
    PowerShell(String),
    Exec { program: String, args: Vec<String> },
    Unsupported { command: String, reason: String },
}

#[cfg(any(windows, test))]
impl WindowsHookLaunch {
    fn review_command(&self) -> String {
        // The leading space reserves these labels: older shell identities
        // were trimmed (and exec identities began with a quoted word).
        // Approval of legacy text can never approve a new launch form.
        match self {
            Self::PowerShell(script) => format!(" PowerShell: {script}"),
            Self::Exec { program, args } => format!(
                " Exec: {}",
                serde_json::to_string(&(program, args)).expect("strings serialize as JSON")
            ),
            Self::Unsupported { command, .. } => command.clone(),
        }
    }
}

impl CommandHook {
    /// Claude Code's `TOOL_HOOK_EXECUTION_TIMEOUT_MS` — ten minutes. Long,
    /// because a hook that runs a test suite is a normal thing to want; the
    /// turn's Esc is the real stop button, and the runner polls for it.
    pub const DEFAULT_TIMEOUT_SECS: u64 = 600;
}

/// What an event selected: the handlers to run, in order, plus whatever was
/// wrong with the config on the way. Warnings are surfaced once and never
/// block — a broken matcher must not take the working handlers down with it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    pub handlers: Vec<CommandHook>,
    pub warnings: Vec<String>,
}

impl HooksFile {
    /// Parse a `hooks.json` body.
    ///
    /// # Errors
    /// The serde message when the file is not valid JSON of this shape. The
    /// caller surfaces it and continues with hooks off — unlike
    /// `PermissionsFile::parse`'s best-effort default, because a hook the user
    /// believes is guarding them and silently is not is worse than no hooks.
    pub fn parse(text: &str) -> Result<Self, String> {
        // An empty file is an empty config, not a parse error: `: > hooks.json`
        // is how a user turns hooks off by hand.
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_str(text).map_err(|err| err.to_string())
    }

    /// This file read from `path`: every group remembers it, so a verdict can
    /// name the `hooks.json` its hook is configured in (`docs/extensions/hooks.md`).
    #[must_use]
    pub fn with_source(mut self, path: &Path) -> Self {
        for group in self.hooks.values_mut().flatten() {
            group.source = Some(path.to_path_buf());
        }
        self
    }

    /// This file with every handler given `env` to run with — a plugin's
    /// hooks and their plugin's directories ([`MatcherGroup::env`]).
    #[must_use]
    pub fn with_env(mut self, env: &[(String, String)]) -> Self {
        for group in self.hooks.values_mut().flatten() {
            group.env = env.to_vec();
        }
        self
    }

    /// This file with each `${NAME}` of `vars` written into every handler's
    /// command and arguments as the text it stands for — Claude Code's rule
    /// for a plugin's hooks, whose directories are substituted inline (and
    /// exported too, [`Self::with_env`]): the review then shows the command
    /// that runs, and two plugins' hooks written alike stay two hooks.
    #[must_use]
    pub fn with_substitutions(mut self, vars: &[(String, String)]) -> Self {
        let substitute = |text: &mut String| {
            for (name, value) in vars {
                let placeholder = format!("${{{name}}}");
                if text.contains(&placeholder) {
                    *text = text.replace(&placeholder, value);
                }
            }
        };
        for group in self.hooks.values_mut().flatten() {
            for handler in &mut group.hooks {
                if let Some(command) = handler.command.as_mut() {
                    substitute(command);
                }
                for arg in handler.args.iter_mut().flatten() {
                    substitute(arg);
                }
            }
        }
        self
    }

    /// This layer with `project`'s matcher groups appended per event — the
    /// project-config union (`docs/config/project-config.md`): purely additive, one
    /// more entry from the loader, no precedence rules to invent. Every
    /// collision is already answered downstream by [`Self::select`]'s rules —
    /// duplicates dedup by command (this layer's copy first, so it wins), any
    /// block wins, `deny` > `ask` > `allow`, contexts concatenate.
    #[must_use]
    pub fn merged(&self, project: &Self) -> Self {
        let mut out = self.clone();
        if out.description.is_none() {
            out.description = project.description.clone();
        }
        for (event, groups) in &project.hooks {
            out.hooks
                .entry(event.clone())
                .or_default()
                .extend(groups.iter().cloned());
        }
        out
    }

    /// Is there nothing here to run? Used to report the `/settings` row as
    /// unavailable rather than advertising a toggle that does nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hooks.values().all(|groups| {
            groups
                .iter()
                .all(|group| group.hooks.iter().all(|h| h.kind != HandlerKind::Command))
        })
    }

    /// The handlers `event` runs for `query` — the tool name for the tool
    /// events, the source/trigger/reason for the rest, `None` for an event
    /// with nothing to match on.
    ///
    /// Duplicates are dropped (first wins): a handler listed under both
    /// `"bash"` and `"*"` runs **once**, matching Claude Code, so a user
    /// broadening a matcher doesn't silently double their linter.
    #[must_use]
    pub fn select(&self, event: HookEvent, query: Option<&str>) -> Selection {
        self.select_within(event, query, self)
    }

    /// An older turn keeps its own handlers, minus any whose exact trust
    /// identity is no longer present. Filter before deduplication: the same
    /// command can still be trusted under another source or matcher.
    pub(crate) fn select_within(
        &self,
        event: HookEvent,
        query: Option<&str>,
        current: &Self,
    ) -> Selection {
        let mut selection = Selection::default();
        let Some(groups) = self.hooks.get(event.name()) else {
            return selection;
        };
        for group in groups {
            let pattern = group.matcher.as_deref();
            if matcher::invalid_regex(pattern) {
                selection.warnings.push(format!(
                    "hooks.json: {} matcher {:?} is not a valid regex — skipped",
                    event.name(),
                    pattern.unwrap_or_default()
                ));
                continue;
            }
            // An event with nothing to match on (Stop, SessionEnd's reason
            // aside) runs every group, matcher or not — Claude Code's rule.
            let matches = if event.matches_tool_names() {
                matcher::matches_tool
            } else {
                matcher::matches
            };
            if let Some(query) = query
                && !matches(pattern, query)
            {
                continue;
            }
            for handler in &group.hooks {
                match handler.resolve() {
                    Ok(mut hook) => {
                        if !std::ptr::eq(self, current)
                            && !current.hooks.get(event.name()).is_some_and(|groups| {
                                groups.iter().any(|g| {
                                    g.source == group.source
                                        && g.env == group.env
                                        && matcher::constraint(g.matcher.as_deref())
                                            == matcher::constraint(pattern)
                                        && g.hooks.iter().any(|h| {
                                            h.runnable_command().as_deref() == Some(&hook.command)
                                        })
                                })
                            })
                        {
                            continue;
                        }
                        hook.source.clone_from(&group.source);
                        hook.env.clone_from(&group.env);
                        // `"async": true` parses so a config shared with
                        // another tool loads, but every v1 hook is
                        // synchronous. Running it inline is the safe reading
                        // of a flag we don't honour — the alternative is
                        // skipping a guard the user thinks is armed — so say
                        // so rather than changing the timing silently.
                        if handler.is_async {
                            selection.warnings.push(format!(
                                "hooks.json: {} handler {:?} is \"async\" — run synchronously",
                                event.name(),
                                hook.command
                            ));
                        }
                        if !selection.handlers.iter().any(|h| h.command == hook.command) {
                            selection.handlers.push(hook);
                        }
                    }
                    Err(warning) => selection
                        .warnings
                        .push(format!("hooks.json: {} {warning}", event.name())),
                }
            }
        }
        selection
    }
}

impl HookHandler {
    /// The command or launch description for the trust review
    /// (`docs/config/config-review.md`), or `None` for a handler skipped at
    /// selection. Legacy shell commands retain their identity on Windows so
    /// an already trusted guard still reports its failed launch.
    #[must_use]
    pub fn runnable_command(&self) -> Option<String> {
        self.resolve().ok().map(|hook| hook.command)
    }

    /// The runnable form, or why this handler is being skipped.
    fn resolve(&self) -> Result<CommandHook, String> {
        if let HandlerKind::Other(kind) = &self.kind {
            return Err(format!(
                "handler type {kind:?} is not \"command\" — skipped"
            ));
        }
        if let Some(condition) = &self.if_condition {
            return Err(format!(
                "handler has an \"if\" condition ({condition:?}) we don't evaluate — \
                 skipped rather than run unscoped"
            ));
        }
        // `shell` is ignored in the exec form, which runs no shell of its own.
        #[cfg(not(windows))]
        if self.args.is_none() && self.shell.as_deref() == Some("powershell") {
            return Err("handler asks for powershell — skipped (hooks run under sh)".to_string());
        }
        let command = self
            .command
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| "command handler has no command — skipped".to_string())?;
        #[cfg(not(windows))]
        let command = match &self.args {
            Some(args) => std::iter::once(command)
                .chain(args.iter().map(String::as_str))
                .map(exec_word)
                .collect::<Vec<_>>()
                .join(" "),
            None => command.to_string(),
        };
        #[cfg(windows)]
        let launch = self.windows_launch(command);
        #[cfg(windows)]
        let command = launch.review_command();
        Ok(CommandHook {
            command,
            #[cfg(windows)]
            launch,
            timeout_secs: self
                .timeout
                .filter(|t| *t > 0)
                .unwrap_or(CommandHook::DEFAULT_TIMEOUT_SECS),
            status_message: self.status_message.clone(),
            source: None,
            env: Vec::new(),
        })
    }

    #[cfg(any(windows, test))]
    fn windows_launch(&self, command: &str) -> WindowsHookLaunch {
        if let Some(args) = &self.args {
            WindowsHookLaunch::Exec {
                program: command.to_string(),
                args: args.clone(),
            }
        } else if self.shell.as_deref() == Some("powershell") {
            WindowsHookLaunch::PowerShell(command.to_string())
        } else {
            let reason = match self.shell.as_deref() {
                None => "an unmarked shell hook is not run on Windows".to_string(),
                Some(shell) => format!("shell {shell:?} is not supported on Windows"),
            };
            WindowsHookLaunch::Unsupported {
                command: command.to_string(),
                reason: format!(
                    "{reason}; use an explicitly PowerShell-authored script or executable args"
                ),
            }
        }
    }
}

/// The path placeholders an exec-form argument may hold — each still the
/// directory it names, read from the variable the runner exports under the
/// same name.
const PATH_PLACEHOLDERS: &[&str] = &[
    "CLAUDE_PROJECT_DIR",
    "ALTER_ZERO_PROJECT_DIR",
    "CLAUDE_PLUGIN_ROOT",
    "CLAUDE_PLUGIN_DATA",
    "PLUGIN_ROOT",
    "PLUGIN_DATA",
];

/// Resolve just the documented exec placeholders, in one word, without
/// evaluating variable references or re-parsing the replacement text.
#[cfg(any(windows, test))]
pub(crate) fn expand_exec_word<'a>(
    text: &str,
    lookup: impl Fn(&str) -> Option<&'a std::ffi::OsStr>,
) -> std::ffi::OsString {
    let mut expanded = std::ffi::OsString::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        if let Some(name) = after
            .find('}')
            .map(|end| &after[..end])
            .filter(|name| PATH_PLACEHOLDERS.contains(name))
        {
            expanded.push(&rest[..start]);
            if let Some(value) = lookup(name) {
                expanded.push(value);
            }
            rest = &after[name.len() + 1..];
        } else {
            expanded.push(&rest[..start + 2]);
            rest = after;
        }
    }
    expanded.push(rest);
    expanded
}

/// One exec-form word as `sh -c` must be handed it to read it back exactly:
/// the text single-quoted, a path placeholder spliced in as the variable
/// it names, double-quoted — `${CLAUDE_PROJECT_DIR}/x` is
/// `"$CLAUDE_PROJECT_DIR"'/x'` — and an empty word `''`.
#[cfg(not(windows))]
fn exec_word(text: &str) -> String {
    fn literal(out: &mut String, text: &str) {
        if !text.is_empty() {
            out.push('\'');
            out.push_str(&text.replace('\'', "'\\''"));
            out.push('\'');
        }
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let name = after
            .find('}')
            .map(|end| &after[..end])
            .filter(|name| PATH_PLACEHOLDERS.contains(name));
        match name {
            Some(name) => {
                literal(&mut out, &rest[..start]);
                out.push_str(&format!("\"${name}\""));
                rest = &after[name.len() + 1..];
            }
            None => {
                literal(&mut out, &rest[..start + 2]);
                rest = after;
            }
        }
    }
    literal(&mut out, rest);
    if out.is_empty() {
        out.push_str("''");
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    const SAMPLE: &str = r#"{
      "description": "guards",
      "hooks": {
        "PreToolUse": [
          {
            "matcher": "bash|write",
            "hooks": [
              { "type": "command", "command": "./guard.sh", "timeout": 10,
                "statusMessage": "checking…" }
            ]
          }
        ]
      }
    }"#;

    fn parse(text: &str) -> HooksFile {
        HooksFile::parse(text).expect("fixture should parse")
    }

    #[test]
    fn the_documented_file_shape_parses_with_every_field() {
        let file = parse(SAMPLE);
        assert_eq!(file.description.as_deref(), Some("guards"));
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        assert_eq!(selection.warnings, Vec::<String>::new());
        assert_eq!(
            selection.handlers,
            vec![CommandHook {
                command: "./guard.sh".to_string(),
                #[cfg(windows)]
                launch: parse(SAMPLE).hooks["PreToolUse"][0].hooks[0].windows_launch("./guard.sh"),
                timeout_secs: 10,
                status_message: Some("checking…".to_string()),
                source: None,
                env: Vec::new(),
            }]
        );
    }

    #[test]
    fn a_selected_handler_knows_the_file_it_came_from() {
        // The user's file and a trusted project's, merged as the loader
        // merges them: each handler keeps the hooks.json it was read from, so
        // a verdict can tell the model where its hook is configured.
        let user = Path::new("/home/u/.alter-zero/hooks.json");
        let project = Path::new("/repo/.alter-zero/hooks.json");
        let merged = parse(SAMPLE).with_source(user).merged(
            &parse(
                r#"{"hooks":{"PreToolUse":[{"hooks":[
                     {"type":"command","command":"./project.sh"}]}]}}"#,
            )
            .with_source(project),
        );
        let files: Vec<(String, Option<PathBuf>)> = merged
            .select(HookEvent::PreToolUse, Some("bash"))
            .handlers
            .into_iter()
            .map(|hook| (hook.command, hook.source))
            .collect();
        assert_eq!(
            files,
            vec![
                ("./guard.sh".to_string(), Some(user.to_path_buf())),
                ("./project.sh".to_string(), Some(project.to_path_buf())),
            ]
        );
        // A config parsed from text alone came from no file.
        assert_eq!(
            parse(SAMPLE)
                .select(HookEvent::PreToolUse, Some("bash"))
                .handlers[0]
                .source,
            None
        );
    }

    #[test]
    fn a_non_matching_query_selects_nothing() {
        assert!(
            parse(SAMPLE)
                .select(HookEvent::PreToolUse, Some("read"))
                .handlers
                .is_empty()
        );
    }

    #[test]
    fn an_event_with_no_entry_selects_nothing() {
        assert!(
            parse(SAMPLE)
                .select(HookEvent::PostToolUse, Some("bash"))
                .handlers
                .is_empty()
        );
    }

    #[test]
    fn an_absent_timeout_takes_the_default() {
        let file =
            parse(r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"./x.sh"}]}]}}"#);
        let selection = file.select(HookEvent::Stop, None);
        assert_eq!(
            selection.handlers[0].timeout_secs,
            CommandHook::DEFAULT_TIMEOUT_SECS
        );
    }

    #[test]
    fn an_event_with_no_match_query_runs_every_group_matcher_or_not() {
        // Stop has nothing to match on; a matcher on its group must not
        // silently disable it.
        let file = parse(
            r#"{"hooks":{"Stop":[{"matcher":"whatever","hooks":[
                 {"type":"command","command":"./x.sh"}]}]}}"#,
        );
        assert_eq!(file.select(HookEvent::Stop, None).handlers.len(), 1);
    }

    #[test]
    fn a_handler_type_we_do_not_implement_is_skipped_with_a_warning() {
        let file = parse(
            r#"{"hooks":{"PreToolUse":[{"hooks":[
                 {"type":"mcp_tool","command":"ignored"},
                 {"type":"command","command":"./ok.sh"}]}]}}"#,
        );
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        assert_eq!(
            selection.handlers.len(),
            1,
            "the command handler still runs"
        );
        assert_eq!(selection.handlers[0].command, "./ok.sh");
        assert_eq!(selection.warnings.len(), 1);
        assert!(
            selection.warnings[0].contains("not \"command\""),
            "{:?}",
            selection.warnings
        );
    }

    #[test]
    fn an_event_name_we_do_not_model_loads_fine_and_never_fires() {
        let file = parse(
            r#"{"hooks":{"FileChanged":[{"hooks":[{"type":"command","command":"./x.sh"}]}]}}"#,
        );
        for &event in HookEvent::ALL {
            assert!(file.select(event, Some("bash")).handlers.is_empty());
        }
    }

    #[test]
    fn a_command_handler_with_no_command_is_skipped_with_a_warning() {
        let file = parse(r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command"}]}]}}"#);
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        assert!(selection.handlers.is_empty());
        assert_eq!(selection.warnings.len(), 1);
        assert!(selection.warnings[0].contains("no command"));
    }

    #[test]
    fn an_uncompilable_matcher_is_skipped_and_warned_not_silently_matched() {
        let file = parse(
            r#"{"hooks":{"PreToolUse":[
                 {"matcher":"[","hooks":[{"type":"command","command":"./bad.sh"}]},
                 {"matcher":"bash","hooks":[{"type":"command","command":"./ok.sh"}]}]}}"#,
        );
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        assert_eq!(selection.handlers.len(), 1);
        assert_eq!(selection.handlers[0].command, "./ok.sh");
        assert_eq!(selection.warnings.len(), 1);
        assert!(selection.warnings[0].contains("not a valid regex"));
    }

    #[test]
    fn the_same_command_matched_twice_runs_once() {
        let file = parse(
            r#"{"hooks":{"PreToolUse":[
                 {"matcher":"bash","hooks":[{"type":"command","command":"./lint.sh"}]},
                 {"matcher":"*","hooks":[{"type":"command","command":"./lint.sh"}]}]}}"#,
        );
        assert_eq!(
            file.select(HookEvent::PreToolUse, Some("bash"))
                .handlers
                .len(),
            1
        );
    }

    #[test]
    fn handlers_keep_their_configured_order_across_groups() {
        let file = parse(
            r#"{"hooks":{"PreToolUse":[
                 {"matcher":"bash","hooks":[{"type":"command","command":"./a.sh"}]},
                 {"matcher":"*","hooks":[{"type":"command","command":"./b.sh"}]}]}}"#,
        );
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        let commands: Vec<&str> = selection
            .handlers
            .iter()
            .map(|h| h.command.as_str())
            .collect();
        assert_eq!(commands, vec!["./a.sh", "./b.sh"]);
    }

    #[test]
    fn a_claude_code_spelling_selects_this_apps_tool() {
        // The port's whole point is that a config written for Claude Code
        // works here unchanged — and the single most common matcher in the
        // wild is `"Bash"`. Exact-equality stays (per alternative), but each
        // alternative also matches the Claude Code spelling of our tools.
        let cases = [
            ("Bash", "bash"),
            ("Write|Edit", "edit"),
            ("^Bash$", "bash"),
            ("Task", "agent"),
            ("Read", "read"),
            // `Skill` is the reference's spelling of the skill loader; a guard
            // that audits which skills a session pulls in is written against
            // it (`docs/extensions/skills.md`).
            ("Skill", "skill"),
            // No reference spelling here — the cell header's name, the one a
            // user sees, answers for each companion (docs/tools/bash-tools.md).
            ("BashSend", "bashsend"),
            ("BashWait", "bashwait"),
            ("BashKill", "bashkill"),
            ("BashList", "bashlist"),
            ("BashSession", "bash_session"),
            // The agent companions the same way (docs/agents/agent-tools.md).
            ("AgentSend", "agentsend"),
            ("AgentOutput", "agentoutput"),
            ("AgentKill", "agentkill"),
            ("AgentList", "agentlist"),
            // The image tool the same way: its header's name (docs/tools/imagegen.md).
            ("ImageGen", "imagegen"),
        ];
        for (matcher, query) in cases {
            let file = parse(&format!(
                r#"{{"hooks":{{"PreToolUse":[{{"matcher":{m},"hooks":[
                     {{"type":"command","command":"./x.sh"}}]}}]}}}}"#,
                m = serde_json::to_string(matcher).unwrap()
            ));
            assert_eq!(
                file.select(HookEvent::PreToolUse, Some(query))
                    .handlers
                    .len(),
                1,
                "{matcher:?} must select {query:?}"
            );
        }
        // Still exact: an alias is a second exact name, not a prefix rule.
        let file = parse(
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[
                 {"type":"command","command":"./x.sh"}]}]}}"#,
        );
        assert!(
            file.select(HookEvent::PreToolUse, Some("bashoutput"))
                .handlers
                .is_empty()
        );
        assert!(
            file.select(HookEvent::PreToolUse, Some("bashsend"))
                .handlers
                .is_empty(),
            "a guard on `Bash` is a guard on commands, not on every companion"
        );
    }

    #[test]
    fn powershell_tool_matching_includes_launcher_guards_but_not_for_companions() {
        let select = |pattern: &str, event: HookEvent, name: &str| {
            let file = parse(
                &serde_json::json!({ "hooks": { (event.name()): [{
                "matcher": pattern,
                "hooks": [{"type": "command", "command": "guard", "args": []}]
            }] } })
                .to_string(),
            );
            file.select(event, Some(name)).handlers.len()
        };
        for guard in [
            "powershell",
            "PowerShell",
            "Bash",
            "bash",
            "^Bash$",
            "^bash$",
        ] {
            assert_eq!(
                select(guard, HookEvent::PreToolUse, "powershell"),
                1,
                "{guard}"
            );
            assert_eq!(
                select(guard, HookEvent::PreToolUse, "powershellwait"),
                0,
                "{guard}"
            );
        }
        for (label, wire) in [
            ("PowerShellWait", "powershellwait"),
            ("PowerShellKill", "powershellkill"),
            ("PowerShellList", "powershelllist"),
        ] {
            assert_eq!(select(label, HookEvent::PreToolUse, wire), 1);
        }
        assert_eq!(select("PowerShell", HookEvent::PreToolUse, "bash"), 0);
        assert_eq!(select("Bash", HookEvent::SubagentStart, "powershell"), 0);
    }

    #[test]
    fn agent_types_are_never_aliased() {
        // The alias table maps *tool names*; a SubagentStart matcher gates on
        // the agent type, which has no Claude Code spelling to borrow.
        let file = parse(
            r#"{"hooks":{"SubagentStart":[{"matcher":"Explore","hooks":[
                 {"type":"command","command":"./x.sh"}]}]}}"#,
        );
        assert!(
            file.select(HookEvent::SubagentStart, Some("explore"))
                .handlers
                .is_empty(),
            "agent types match case-sensitively, no aliases"
        );
    }

    #[test]
    fn a_handler_with_an_if_condition_is_skipped_not_run_unscoped() {
        // Claude Code's `if` field is a permission-rule pre-filter
        // (`"Bash(git *)"`). We don't evaluate those; running the handler
        // anyway would run it *wider than the author scoped it*, so the
        // conservative reading is to skip it and say so.
        let file = parse(
            r#"{"hooks":{"PreToolUse":[{"hooks":[
                 {"type":"command","command":"./scoped.sh","if":"Bash(git *)"},
                 {"type":"command","command":"./ok.sh"}]}]}}"#,
        );
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        assert_eq!(selection.handlers.len(), 1);
        assert_eq!(selection.handlers[0].command, "./ok.sh");
        assert_eq!(selection.warnings.len(), 1);
        assert!(
            selection.warnings[0].contains("\"if\""),
            "{:?}",
            selection.warnings
        );
    }

    #[test]
    fn windows_powershell_is_an_opt_in_to_a_distinct_launch() {
        let file = parse(
            r#"{"hooks":{"Stop":[{"hooks":[
                {"type":"command","command":"Write-Output 'café'","shell":"powershell"},
                {"type":"command","command":"Write-Output 'café'","shell":"bash"},
                {"type":"command","command":"Write-Output 'café'"}
            ]}]}}"#,
        );
        let [powershell, bash, unmarked] = file.hooks["Stop"][0].hooks.as_slice() else {
            panic!("three versions of the same script");
        };
        let script = "Write-Output 'café'";
        let launch = powershell.windows_launch(script);
        assert_eq!(launch, WindowsHookLaunch::PowerShell(script.into()));
        let approved = launch.review_command();
        for handler in [bash, unmarked] {
            let launch = handler.windows_launch(script);
            assert!(matches!(launch, WindowsHookLaunch::Unsupported { .. }));
            assert_eq!(
                launch.review_command(),
                script,
                "preserve the legacy identity"
            );
            assert_ne!(launch.review_command(), approved);
        }
    }

    #[test]
    fn windows_exec_launch_keeps_words_and_only_expands_path_placeholders() {
        use std::ffi::OsStr;
        let file = parse(
            r#"{"hooks":{"Stop":[{"hooks":[{"command":"./check.exe","shell":"bash",
                "args":["","it's $HOME & echo","${ALTER_ZERO_PROJECT_DIR}/a b","${UNCHANGED}"]}]}]}}"#,
        );
        let handler = &file.hooks["Stop"][0].hooks[0];
        let launch = handler.windows_launch("./check.exe");
        assert!(launch.review_command().starts_with(" Exec: "));
        let WindowsHookLaunch::Exec { program, args } = launch else {
            panic!("args select direct exec, regardless of shell");
        };
        assert_eq!(program, "./check.exe");
        let root = OsStr::new(r"C:\a ${PLUGIN_ROOT}");
        let words: Vec<_> = args
            .iter()
            .map(|word| {
                expand_exec_word(word, |name| {
                    (name == "ALTER_ZERO_PROJECT_DIR").then_some(root)
                })
            })
            .collect();
        assert_eq!(
            words,
            [
                "",
                "it's $HOME & echo",
                r"C:\a ${PLUGIN_ROOT}/a b",
                "${UNCHANGED}"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_powershell_handler_is_skipped_and_a_bash_one_runs() {
        let file = parse(
            r#"{"hooks":{"PreToolUse":[{"hooks":[
                 {"type":"command","command":"./win.ps1","shell":"powershell"},
                 {"type":"command","command":"./nix.sh","shell":"bash"}]}]}}"#,
        );
        let selection = file.select(HookEvent::PreToolUse, Some("bash"));
        assert_eq!(selection.handlers.len(), 1);
        assert_eq!(selection.handlers[0].command, "./nix.sh");
        assert_eq!(selection.warnings.len(), 1);
        assert!(
            selection.warnings[0].contains("powershell"),
            "{:?}",
            selection.warnings
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_exec_form_handler_runs_each_argument_exactly_as_written() {
        // Claude Code's exec form (`command` + `args`): no shell reads the
        // arguments, so each is one word whatever it holds — quoted for the
        // `sh -c` every hook runs under — while a path placeholder is still
        // the directory it names.
        let file = parse(
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"node",
                "args":["${CLAUDE_PROJECT_DIR}/hooks/check.js","it's $HOME","","--x"]}]}]}}"#,
        );
        assert_eq!(
            file.hooks["Stop"][0].hooks[0].runnable_command().as_deref(),
            Some(r#"'node' "$CLAUDE_PROJECT_DIR"'/hooks/check.js' 'it'\''s $HOME' '' '--x'"#)
        );
        // An empty argument list is still the exec form: the program alone.
        let bare = parse(
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"./fmt","args":[]}]}]}}"#,
        );
        assert_eq!(
            bare.hooks["Stop"][0].hooks[0].runnable_command().as_deref(),
            Some("'./fmt'")
        );
    }

    #[cfg(unix)]
    #[test]
    fn runnable_command_is_the_command_a_handler_would_run() {
        // What the trust review asks about (`docs/config/config-review.md`): exactly
        // the handlers the runner would run, their command as it would run.
        let file = parse(
            r#"{"hooks":{"Stop":[{"hooks":[
                {"type":"command","command":"  ./fmt.sh  "},
                {"type":"command","command":"   "},
                {"type":"prompt","command":"./never.sh"},
                {"type":"command","command":"./scoped.sh","if":"Bash(git *)"},
                {"type":"command","command":"./ps.ps1","shell":"powershell"},
                {"type":"command","command":"./bash.sh","shell":"bash"}
            ]}]}}"#,
        );
        let commands: Vec<Option<String>> = file.hooks["Stop"][0]
            .hooks
            .iter()
            .map(HookHandler::runnable_command)
            .collect();
        assert_eq!(
            commands,
            vec![
                Some("./fmt.sh".to_string()),
                None,
                None,
                None,
                None,
                Some("./bash.sh".to_string()),
            ]
        );
    }

    #[test]
    fn an_empty_file_is_an_empty_config_not_an_error() {
        assert_eq!(HooksFile::parse(""), Ok(HooksFile::default()));
        assert_eq!(HooksFile::parse("  \n "), Ok(HooksFile::default()));
        assert_eq!(HooksFile::parse("{}"), Ok(HooksFile::default()));
    }

    #[test]
    fn a_malformed_file_is_an_error_not_a_silent_empty_config() {
        assert!(HooksFile::parse("{ not json").is_err());
        // A typo'd key is caught too — deny_unknown_fields — so a user who
        // wrote "hook" instead of "hooks" hears about it.
        assert!(HooksFile::parse(r#"{"hook":{}}"#).is_err());
    }

    #[test]
    fn is_empty_reports_whether_anything_can_actually_run() {
        assert!(HooksFile::default().is_empty());
        assert!(parse(r#"{"hooks":{"PreToolUse":[]}}"#).is_empty());
        assert!(parse(r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"prompt"}]}]}}"#).is_empty());
        assert!(!parse(SAMPLE).is_empty());
    }

    #[test]
    fn merged_unions_the_events_of_both_layers() {
        let user = parse(SAMPLE);
        let project =
            parse(r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"./fmt.sh"}]}]}}"#);
        let merged = user.merged(&project);
        // The user's event survives untouched…
        assert_eq!(
            merged.select(HookEvent::PreToolUse, Some("bash")).handlers[0].command,
            "./guard.sh"
        );
        // …and the project's event is one more entry from the loader.
        assert_eq!(
            merged.select(HookEvent::Stop, None).handlers[0].command,
            "./fmt.sh"
        );
        assert!(!merged.is_empty());
    }

    #[test]
    fn merged_appends_project_groups_after_the_users() {
        let user = parse(SAMPLE);
        let project = parse(
            r#"{"hooks":{"PreToolUse":[{"matcher":"bash","hooks":[{"type":"command","command":"./extra.sh"}]}]}}"#,
        );
        let merged = user.merged(&project);
        let commands: Vec<String> = merged
            .select(HookEvent::PreToolUse, Some("bash"))
            .handlers
            .into_iter()
            .map(|h| h.command)
            .collect();
        // Union order: the user layer first, the project layer appended.
        assert_eq!(commands, vec!["./guard.sh", "./extra.sh"]);
    }

    #[test]
    fn a_command_listed_by_both_layers_still_runs_once() {
        let user = parse(SAMPLE);
        let project = parse(
            r#"{"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"./guard.sh"}]}]}}"#,
        );
        let merged = user.merged(&project);
        // `select`'s dedup-by-command answers the cross-layer duplicate too:
        // the user's copy (first) wins, and the guard runs once.
        assert_eq!(
            merged.select(HookEvent::PreToolUse, Some("bash")).handlers,
            vec![CommandHook {
                command: "./guard.sh".to_string(),
                #[cfg(windows)]
                launch: parse(SAMPLE).hooks["PreToolUse"][0].hooks[0].windows_launch("./guard.sh"),
                timeout_secs: 10,
                status_message: Some("checking…".to_string()),
                source: None,
                env: Vec::new(),
            }]
        );
    }

    #[test]
    fn merged_keeps_the_first_description_present() {
        let user = parse(SAMPLE);
        let project = parse(r#"{"description":"project guards","hooks":{}}"#);
        assert_eq!(user.merged(&project).description.as_deref(), Some("guards"));
        // Without a user description, the project's fills in.
        assert_eq!(
            HooksFile::default().merged(&project).description.as_deref(),
            Some("project guards")
        );
    }

    #[test]
    fn merging_two_empty_layers_is_still_empty() {
        assert!(
            HooksFile::default()
                .merged(&HooksFile::default())
                .is_empty()
        );
    }

    #[test]
    fn a_stamped_file_hands_its_handlers_their_variables() {
        // A plugin's hooks: every handler runs with its plugin's directories,
        // and the command itself is left exactly as written.
        let env = vec![
            ("CLAUDE_PLUGIN_ROOT".to_string(), "/plugins/p".to_string()),
            ("PLUGIN_DATA".to_string(), "/data/p".to_string()),
        ];
        let file = parse(
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command",
                "command":"sh \"${CLAUDE_PLUGIN_ROOT}/hooks/run.sh\""}]}]}}"#,
        )
        .with_env(&env);
        let selection = file.select(HookEvent::Stop, None);
        assert_eq!(selection.handlers.len(), 1);
        assert_eq!(selection.handlers[0].env, env);
        assert_eq!(
            selection.handlers[0].command,
            r#"sh "${CLAUDE_PLUGIN_ROOT}/hooks/run.sh""#
        );
        // The stamp survives a merge beside a file that has none, each
        // handler keeping its own.
        let merged = parse(SAMPLE).merged(&file);
        assert!(
            merged.select(HookEvent::PreToolUse, Some("bash")).handlers[0]
                .env
                .is_empty()
        );
        assert_eq!(merged.select(HookEvent::Stop, None).handlers[0].env, env);
    }
}
