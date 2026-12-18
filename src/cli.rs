//! Command-line arguments — the pure core of `--help`, the `[PROMPT]`
//! shortcut, `--continue` and `--resume` (see `docs/cli/cli.md`).
//!
//! Claude-Code-style session flags: `--continue` reopens the newest
//! conversation recorded in the current directory, `--resume {id}` a
//! specific one, bare `--resume` boots into the `/resume` picker, a quoted
//! `[PROMPT]` is sent as the first turn of whichever session those open —
//! and a quit that recorded anything prints [`resume_hint`]'s copy-paste
//! command. The system prompt flags (`--system-prompt`,
//! `--append-system-prompt` and their `-file` forms, `docs/context/system-prompt.md`)
//! parse here to a [`SystemText`]; the files are read at the boundary, and
//! what their bytes come to is [`system_prompt_file_text`]'s verdict.
//!
//! This module owns the parse (`argv` → [`Cli`], with usage errors as
//! `Err(message)`), the two `--help` pages ([`help`], rendered plain or in
//! the app's colour by [`HelpStyle`]), the usage-error trailer
//! ([`usage_error`]), the colour rule ([`colour_enabled`]) and the exit
//! hint's exact shape. Everything impure — reading `std::env::args`,
//! asking whether stdout is a terminal, resolving a flag to a rollout
//! *path* (the sessions-dir scan), printing, exiting — stays at the
//! boundary (`tui::startup`), which runs the parse *after* the
//! detached-exec hook (invariant 1: a helper re-exec never parses TUI
//! flags).
//!
//! A first argument of `mcp` routes to the subcommand family instead
//! (`docs/cli/mcp-cli.md`): `mcp add`/`add-json`/`remove`/`get`/`list` manage
//! the **user** MCP config file (`docs/extensions/mcp.md`) from a script, answered at
//! the same pre-TUI boundary as the session flags. The grammar and its
//! mapping onto [`McpServerConfig`] live here; the file I/O is the
//! boundary's (`tui::mcp_cli`).

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use unicode_width::UnicodeWidthStr;

use crate::headless::OutputFormat;
use crate::mcp::{self, McpServerConfig};
use crate::permission::PermissionMode;

/// One parsed invocation: a TUI run ([`Cli::Session`] — the flagless
/// default included), one of the two print-and-exit flags, or the `mcp`
/// subcommand family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    /// Run the TUI: how the session starts, plus the optional `[PROMPT]`
    /// sent as its first turn.
    Session(SessionArgs),
    /// `--help` / `-h`: print the main [`help`] page and exit.
    Help,
    /// `--version` / `-V`: print the version line and exit.
    Version,
    /// `mcp …` as the first argument: manage the user MCP config file
    /// (`docs/cli/mcp-cli.md`).
    Mcp(McpCli),
    /// `plugin …` as the first argument: install and manage plugins and the
    /// marketplaces they come from (`docs/extensions/plugins.md` *From a shell*).
    Plugin(PluginCli),
    /// `update` as the first argument: install the newest release over this
    /// binary when one is out (`docs/distribution/update.md`). Takes nothing.
    Update,
    /// `herdr install` adds this agent to Herdr Desktop's local program
    /// table without starting a session (`docs/cli/herdr.md`).
    HerdrInstall,
}

/// A session run's arguments (`docs/cli/cli.md`): which conversation to open,
/// the message to send into it first — `None` opens on an empty composer —
/// where to run, and whether to run with a screen at all (`-p`,
/// `docs/cli/headless.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionArgs {
    /// How the session starts.
    pub start: SessionStart,
    /// The `[PROMPT]` positional, verbatim: the first turn of a fresh
    /// session, or the next turn of the one `--continue`/`--resume {id}`
    /// reopens. Never blank (the parse refuses one), never combined with
    /// the bare picker (likewise). A headless run without one reads its
    /// prompt from stdin.
    pub prompt: Option<String>,
    /// `-C` / `--cwd`: the directory the run starts in — `chdir`ed to before
    /// anything reads the working directory, `--continue`'s search included.
    pub cwd: Option<PathBuf>,
    /// `--permission-mode`: the run's permission posture — the flag form of
    /// `ALTER_ZERO_PERMISSION_MODE`, outranking it and the project's saved
    /// mode, and never saved (`docs/tools/permissions.md`).
    pub permission_mode: Option<PermissionMode>,
    /// `-p` / `--print`: run headless with these options — no screen, the
    /// answer on stdout (`docs/cli/headless.md`). `None` is the TUI.
    pub print: Option<PrintOptions>,
    /// `--system-prompt` / `--system-prompt-file`: the persona for this run,
    /// in place of the built-in one — the flag form of
    /// `ALTER_ZERO_SYSTEM_PROMPT`, outranking it (`docs/context/system-prompt.md`).
    pub system_prompt: Option<SystemText>,
    /// `--append-system-prompt` / `--append-system-prompt-file`: text added
    /// after whichever persona the run has, before its `## Environment`
    /// block (`docs/context/system-prompt.md`).
    pub append_system_prompt: Option<SystemText>,
}

/// Where one of the system prompt flags' text comes from
/// (`docs/context/system-prompt.md`): given inline, or a file the boundary reads —
/// after `-C`, bounded by [`SYSTEM_PROMPT_FILE_MAX_BYTES`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemText {
    /// `--system-prompt` / `--append-system-prompt`: the text, verbatim.
    Inline(String),
    /// `--system-prompt-file` / `--append-system-prompt-file`: the path as
    /// given.
    File(PathBuf),
}

/// The most a system prompt file may hold. A prompt rides every request, so
/// a megabyte of it is already past most context windows — and the bound is
/// what keeps a path like `/dev/zero` from filling memory: the boundary
/// reads one byte past it and no further (`docs/context/system-prompt.md`).
pub const SYSTEM_PROMPT_FILE_MAX_BYTES: usize = 1024 * 1024;

/// What a system prompt file's bytes come to (`docs/context/system-prompt.md`): the
/// text, unchanged, or the run's failure in the words it is reported in —
/// over the cap, not UTF-8, or blank. The size is judged first, since a read
/// cut at the cap can end mid-character. A byte order mark at the start is
/// dropped: it is the file's encoding, not its text, and no trim takes it.
/// `flag` is the file flag as typed, `path` the path as given.
pub fn system_prompt_file_text(flag: &str, path: &Path, bytes: Vec<u8>) -> Result<String, String> {
    let path = path.display();
    if bytes.len() > SYSTEM_PROMPT_FILE_MAX_BYTES {
        return Err(format!("{flag} {path} is larger than 1 MiB"));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{flag} {path} is not UTF-8 text"))?;
    let text = match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    };
    if text.trim().is_empty() {
        return Err(format!("{flag} {path} is empty"));
    }
    Ok(text)
}

/// The line a system prompt file that cannot be opened or read is reported
/// with — the flag, the path as given, and the operating system's `cause`.
#[must_use]
pub fn system_prompt_file_unreadable(flag: &str, path: &Path, cause: &str) -> String {
    format!("Cannot read {flag} {}: {cause}", path.display())
}

/// A headless run's own options (`docs/cli/headless.md`) — the flags that mean
/// nothing with a screen, so the parse refuses them without `-p`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrintOptions {
    /// `--output-format`: how the run reports.
    pub output_format: OutputFormat,
    /// `--max-turns`: the most model replies the lead agent may make over
    /// the whole run — Claude Code's agentic turns. `None` is no limit.
    pub max_turns: Option<NonZeroUsize>,
    /// `--verbose`: log each step of the run to stderr. Without it stderr
    /// says only what went wrong or needs attention.
    pub verbose: bool,
}

/// How a session run begins — the session flags, one-to-one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SessionStart {
    /// No session flag: a fresh conversation.
    #[default]
    Fresh,
    /// `--continue` / `-c`: resume the newest session recorded in this cwd.
    Continue,
    /// `--resume [id]` / `-r`: resume the named session — or, bare, open
    /// the `/resume` picker as the first screen.
    Resume(Option<String>),
}

/// One parsed `mcp` subcommand (`docs/cli/mcp-cli.md`). `add` and `add-json`
/// both resolve to [`McpCli::Add`] here — the JSON path routes through the
/// config module's own entry parser, so there is no second schema to drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpCli {
    /// `mcp add <name> --url …` / `mcp add <name> [--] <command> …` /
    /// `mcp add-json <name> <json>`: the validated name and the entry to
    /// record.
    Add {
        name: String,
        config: McpServerConfig,
        /// `--client-secret`: read the entry's OAuth client secret (from
        /// `MCP_CLIENT_SECRET`, a prompt, or stdin) and keep it with the
        /// tokens — never in the file.
        client_secret: bool,
    },
    /// `mcp remove <name>`.
    Remove { name: String },
    /// `mcp get <name>`.
    Get { name: String },
    /// `mcp list`.
    List,
    /// `-h`/`--help` anywhere in the `mcp` arguments (outside a `--`
    /// command): print the [`HelpPage::Mcp`] page and exit 0.
    Help,
}

/// One parsed `plugin` subcommand (`docs/extensions/plugins.md` *From a shell*). A
/// `<plugin>` is kept as typed — `name` or `name@marketplace` — and resolved
/// against what the marketplaces list at the boundary, which is the only
/// place that knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginCli {
    /// `plugin install <plugin>` (`add`).
    Install { plugin: String },
    /// `plugin uninstall <plugin>` (`remove`, `rm`).
    Uninstall { plugin: String },
    /// `plugin update [<plugin>]` (`upgrade`): one plugin, or every one its
    /// marketplace has a newer copy of.
    Update { plugin: Option<String> },
    /// `plugin enable <plugin>`, in the directory the command runs in.
    Enable { plugin: String },
    /// `plugin disable <plugin>`, likewise.
    Disable { plugin: String },
    /// `plugin list [--available]`.
    List { available: bool },
    /// `plugin marketplace add <source>`.
    MarketplaceAdd { source: String },
    /// `plugin marketplace list`.
    MarketplaceList,
    /// `plugin marketplace update [<name>]`: one, or every git marketplace.
    MarketplaceUpdate { name: Option<String> },
    /// `plugin marketplace remove <name>` (`rm`).
    MarketplaceRemove { name: String },
    /// `-h`/`--help` anywhere in the `plugin` arguments: print the
    /// [`HelpPage::Plugin`] page and exit 0.
    Help,
}

// ===== the --help pages (docs/cli/cli.md) =====

/// The `--help` page's description: what running the command *does*, in
/// one line — both references' shape (codex's "If no subcommand is
/// specified, options will be forwarded to the interactive CLI", Claude
/// Code's "starts an interactive session by default, use -p/--print for
/// non-interactive output"). A help page is opened to find out how to
/// invoke something, so the line answers that and leaves what the app *is*
/// to the README; the sections below carry the rest. Under 80 columns like
/// every row on the page — nothing is wrapped at render time, so the page
/// reads in the source exactly as it prints.
pub const DESCRIPTION: &str = "\
Starts an interactive session by default; with -p, answers once and exits.";

/// Which `--help` page: the binary's own, or the `mcp` subcommand's
/// (`docs/cli/mcp-cli.md`). Both render through the one [`help`] renderer, so
/// they share a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpPage {
    /// `alter-zero --help`.
    Main,
    /// `alter-zero mcp --help`.
    Mcp,
    /// `alter-zero plugin --help`.
    Plugin,
}

/// How a page is dressed. `Plain` emits no escape sequence at all — what a
/// pipe, a log file and the tests receive; `Ansi` colours the title and the
/// section headings **bold cyan** (the app's accent hue in the terminal's
/// own palette — the banner's cyan, the pickers' selection colour), bolds
/// the literals (the program's name, `mcp`, the flags) and leaves the
/// placeholders (`[PROMPT]`, `<COMMAND>`, `[ID]`) bare, the way clap and
/// cargo dress theirs. The two renderings differ by escapes alone; the
/// boundary picks one per stream with [`colour_enabled`] and `IsTerminal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpStyle {
    Plain,
    Ansi,
}

impl HelpStyle {
    /// A section heading, or the page title.
    fn heading(self, text: &str) -> String {
        self.wrap("1;36", text)
    }

    /// A command word or a flag.
    fn literal(self, text: &str) -> String {
        self.wrap("1", text)
    }

    /// A usage error's `error:` lead.
    fn error(self, text: &str) -> String {
        self.wrap("1;31", text)
    }

    /// `ESC[{sgr}m{text}ESC[0m` under `Ansi`, the bare text under `Plain`.
    /// An empty text emits nothing either way — an empty escape pair is
    /// noise a stripped comparison would still catch.
    fn wrap(self, sgr: &str, text: &str) -> String {
        match self {
            Self::Ansi if !text.is_empty() => format!("\x1b[{sgr}m{text}\x1b[0m"),
            Self::Ansi | Self::Plain => text.to_string(),
        }
    }
}

/// The program's name in the pages' source (`{bin} mcp add`), replaced at
/// render time by the name it was run as ([`bin_name`]), so `az --help`
/// reads `Usage: az …` and `alter-zero --help` reads `Usage: alter-zero …`.
/// A token, not the literal name, so a path that merely contains the name
/// (`~/.alter-zero/mcp.json`) is left alone. It sits in titles, `Usage:`
/// forms and descriptions, never in a row's cell, whose width sets the
/// page's columns.
pub(crate) const PROGRAM: &str = "{bin}";

/// The binary's own name, the one every install has (`az` is the short
/// one the install script adds beside it): what [`bin_name`] falls back
/// to when `argv[0]` gives none.
pub(crate) const FULL_NAME: &str = "alter-zero";

/// Columns of indent before every section row.
const HELP_INDENT: usize = 2;
/// Columns between a section's widest literal cell and the descriptions.
const HELP_GAP: usize = 3;
/// The widest cell that sets the description column. A wider one — a long
/// flag with its placeholder — is printed alone on its line and its
/// description starts on the next, clap's rule: widening the column to fit
/// it would squeeze every description on the page. 28 leaves the 47-column
/// descriptions the pages are written to inside 80 (`docs/context/system-prompt.md`).
const HELP_CELL_MAX: usize = 28;
/// The continuation indent under `Usage: ` — the label's own width, so
/// every further form aligns with the first.
const USAGE_CONTINUATION: &str = "       ";

/// One help page's content — rendered by [`help`], never printed as-is.
struct HelpDoc {
    /// The first line, in the heading style: the product's name on the
    /// main page (`Alter Zero`, [`crate::APP_NAME`]), the command on the
    /// subcommand's (`{bin} mcp`, named as it was run: [`PROGRAM`]).
    title: &'static str,
    /// The paragraph under it, plain and pre-wrapped.
    description: &'static str,
    /// The `Usage:` forms as `(literal, rest)` — the command words bolded,
    /// the placeholders after them bare.
    usage: &'static [(&'static str, &'static str)],
    /// The sections in print order.
    sections: &'static [Section],
}

/// A heading over aligned rows.
struct Section {
    heading: &'static str,
    rows: &'static [Row],
}

/// One `  {literal}{placeholder}   {description}` row. The description's
/// further lines continue at the description column.
struct Row {
    /// The bold part (`-r, --resume`, `mcp`) — empty for a bare positional.
    literal: &'static str,
    /// The bare part beside it (` [ID]`, `[PROMPT]`), leading space included.
    placeholder: &'static str,
    description: &'static str,
}

const MAIN_DOC: HelpDoc = HelpDoc {
    title: crate::APP_NAME,
    description: DESCRIPTION,
    usage: &[
        ("{bin}", " [OPTIONS] [PROMPT]"),
        ("{bin} -p", " [OPTIONS] [PROMPT]"),
        ("{bin} mcp", " <COMMAND>"),
        ("{bin} plugin", " <COMMAND>"),
        ("{bin} update", ""),
        ("{bin} herdr install", ""),
    ],
    sections: &[
        Section {
            heading: "Commands:",
            rows: &[
                Row {
                    literal: "mcp",
                    placeholder: "",
                    description: "Manage MCP servers in the user config file —\n\
                                  see {bin} mcp --help",
                },
                Row {
                    literal: "plugin",
                    placeholder: "",
                    description: "Install and manage plugins and marketplaces —\n\
                                  see {bin} plugin --help",
                },
                Row {
                    literal: "update",
                    placeholder: "",
                    description: "Install the newest release over this binary,\n\
                                  if one is out (the checksum-verified installer)",
                },
                Row {
                    literal: "herdr install",
                    placeholder: "",
                    description: "Add the agent profile to Herdr Desktop",
                },
            ],
        },
        Section {
            heading: "Arguments:",
            rows: &[Row {
                literal: "",
                placeholder: "[PROMPT]",
                description: "First message of a new conversation, or the\n\
                              next of the one --continue/--resume reopens",
            }],
        },
        Section {
            heading: "Options:",
            rows: &[
                Row {
                    literal: "-c, --continue",
                    placeholder: "",
                    description: "Continue the most recent conversation recorded\n\
                                  in this directory",
                },
                Row {
                    literal: "-r, --resume",
                    placeholder: " [ID]",
                    description: "Resume a conversation by the id the exit hint\n\
                                  prints — or pick it from a list, given no ID",
                },
                Row {
                    literal: "-C, --cwd",
                    placeholder: " <DIR>",
                    description: "Run in DIR instead of the current directory",
                },
                // A long-only flag lines its `--` up under the others'
                // (clap's four-column pad), so the pad rides the literal.
                Row {
                    literal: "    --permission-mode",
                    placeholder: " <MODE>",
                    description: "manual, edit, auto or master, for this run only",
                },
                // The system prompt flags (docs/context/system-prompt.md). Three of
                // their cells are wider than HELP_CELL_MAX, so their
                // descriptions start on the line under them.
                Row {
                    literal: "    --system-prompt",
                    placeholder: " <TEXT>",
                    description: "Use TEXT as the system prompt for this run, in\n\
                                  place of the built-in one",
                },
                Row {
                    literal: "    --system-prompt-file",
                    placeholder: " <PATH>",
                    description: "The same, with the prompt read from PATH",
                },
                Row {
                    literal: "    --append-system-prompt",
                    placeholder: " <TEXT>",
                    description: "Add TEXT to the system prompt for this run",
                },
                Row {
                    literal: "    --append-system-prompt-file",
                    placeholder: " <PATH>",
                    description: "The same, with the text read from PATH",
                },
                Row {
                    literal: "-h, --help",
                    placeholder: "",
                    description: "Print help",
                },
                Row {
                    literal: "-V, --version",
                    placeholder: "",
                    description: "Print version",
                },
            ],
        },
        // The headless run's own flags (docs/cli/headless.md) — a section of
        // their own, since they mean nothing without -p.
        Section {
            heading: "Print mode:",
            rows: &[
                Row {
                    literal: "-p, --print",
                    placeholder: "",
                    description: "Answer PROMPT (or stdin) with no screen: the\n\
                                  answer on stdout, problems on stderr, then exit",
                },
                Row {
                    literal: "    --output-format",
                    placeholder: " <FORMAT>",
                    description: "text (the answer), json (one result object) or\n\
                                  stream-json (one event per line)",
                },
                Row {
                    literal: "    --max-turns",
                    placeholder: " <N>",
                    description: "Stop after N model replies",
                },
                Row {
                    literal: "    --verbose",
                    placeholder: "",
                    description: "Log each step of the run to stderr",
                },
            ],
        },
    ],
};

const MCP_DOC: HelpDoc = HelpDoc {
    title: "{bin} mcp",
    description: "\
Manage MCP servers in the user config file (ALTER_ZERO_MCP_FILE, else
~/.alter-zero/mcp.json) from a script — inside the app, /mcp manages them live.",
    usage: &[
        (
            "{bin} mcp add",
            " <name> --url <URL> [--transport http|sse] [-H \"Name: Value\"]...",
        ),
        (
            "{bin} mcp add",
            " <name> [-e KEY=VALUE]... [--] <command> [args...]",
        ),
        ("{bin} mcp add-json", " <name> <json>"),
        ("{bin} mcp remove", " <name>"),
        ("{bin} mcp get", " <name>"),
        ("{bin} mcp list", ""),
    ],
    sections: &[Section {
        heading: "Options:",
        rows: &[
            Row {
                literal: "-t, --transport",
                placeholder: " <T>",
                description: "Pin the transport — http or sse with --url, stdio with\n\
                              a command; a bare --url tries streamable HTTP first and\n\
                              falls back to legacy SSE",
            },
            Row {
                literal: "-e, --env",
                placeholder: " KEY=VALUE",
                description: "Environment variable for a stdio server (repeatable)",
            },
            Row {
                literal: "-H, --header",
                placeholder: " <H>",
                description: "\"Name: Value\" header for a remote server (repeatable)",
            },
            Row {
                literal: "--client-id",
                placeholder: " <ID>",
                description: "Pre-registered OAuth client, for a server whose\n\
                              login provider registers none",
            },
            Row {
                literal: "--client-secret",
                placeholder: "",
                description: "Ask for its secret (or read MCP_CLIENT_SECRET) and\n\
                              keep it with the tokens, never in the file",
            },
            Row {
                literal: "--callback-port",
                placeholder: " <N>",
                description: "The port the client's redirect URI names",
            },
            Row {
                literal: "-h, --help",
                placeholder: "",
                description: "Print help",
            },
        ],
    }],
};

const PLUGIN_DOC: HelpDoc = HelpDoc {
    title: "{bin} plugin",
    description: "\
Install and manage plugins — Agent Plugins, Claude Code and Codex plugins —
from the marketplaces you add; enable and disable act on the directory they
run in. Inside the app, /plugins does the same.",
    usage: &[
        ("{bin} plugin install", " <plugin>[@<marketplace>]"),
        ("{bin} plugin uninstall", " <plugin>[@<marketplace>]"),
        ("{bin} plugin update", " [<plugin>[@<marketplace>]]"),
        ("{bin} plugin enable", " <plugin>[@<marketplace>]"),
        ("{bin} plugin disable", " <plugin>[@<marketplace>]"),
        ("{bin} plugin list", " [--available]"),
        ("{bin} plugin marketplace add", " <source>"),
        ("{bin} plugin marketplace list", ""),
        ("{bin} plugin marketplace update", " [<name>]"),
        ("{bin} plugin marketplace remove", " <name>"),
    ],
    sections: &[
        Section {
            heading: "Arguments:",
            rows: &[
                Row {
                    literal: "",
                    placeholder: "<plugin>",
                    description: "A plugin's name — with @<marketplace> when more\n\
                                  than one marketplace lists it",
                },
                Row {
                    literal: "",
                    placeholder: "<source>",
                    description: "owner/repo[@ref], a git URL[#ref], or a path to a\n\
                                  directory holding a marketplace or one plugin",
                },
            ],
        },
        Section {
            heading: "Options:",
            rows: &[
                Row {
                    literal: "    --available",
                    placeholder: "",
                    description: "With list: every plugin the marketplaces offer,\n\
                                  not only the installed ones",
                },
                Row {
                    literal: "-h, --help",
                    placeholder: "",
                    description: "Print help",
                },
            ],
        },
    ],
};

impl HelpPage {
    const fn doc(self) -> &'static HelpDoc {
        match self {
            Self::Main => &MAIN_DOC,
            Self::Mcp => &MCP_DOC,
            Self::Plugin => &PLUGIN_DOC,
        }
    }
}

/// Render a `--help` page (`docs/cli/cli.md`): the title, the description, the
/// `Usage:` forms (each further one indented to the first), then each
/// section's heading over its rows — two columns of indent, the literal
/// cell padded to the page's widest, three more columns, the description,
/// its further lines continuing at that column. A cell wider than
/// `HELP_CELL_MAX` sets no column: it stands alone on its line and its
/// description starts on the next, at the column. Padding is
/// measured on the plain text, so the columns line up under either style.
/// `program` is the command's name as the page prints it — [`bin_name`] of
/// `argv[0]`, so `az --help` reads `Usage: az [OPTIONS] [PROMPT]`.
/// No trailing newline: the caller's `println!` supplies it.
#[must_use]
pub fn help(page: HelpPage, style: HelpStyle, program: &str) -> String {
    let doc = page.doc();
    let mut out = style.heading(&doc.title.replace(PROGRAM, program));
    out.push_str("\n\n");
    out.push_str(&doc.description.replace(PROGRAM, program));
    out.push_str("\n\n");
    out.push_str(&usage_block(doc, style, program));
    // One description column for the whole page — the widest cell of ANY
    // section — so `mcp`, `[PROMPT]` and the options read as one table.
    let column = HELP_INDENT
        + HELP_GAP
        + doc
            .sections
            .iter()
            .flat_map(|section| section.rows)
            .map(|row| row.literal.width() + row.placeholder.width())
            .filter(|&cell| cell <= HELP_CELL_MAX)
            .max()
            .unwrap_or(0);
    for section in doc.sections {
        out.push_str("\n\n");
        out.push_str(&style.heading(section.heading));
        for row in section.rows {
            let cell = row.literal.width() + row.placeholder.width();
            let cell_width = HELP_INDENT + cell;
            // A cell too wide for the column stands alone on its line.
            let alone = cell > HELP_CELL_MAX;
            if alone {
                out.push('\n');
                out.push_str(&" ".repeat(HELP_INDENT));
                out.push_str(&style.literal(row.literal));
                out.push_str(row.placeholder);
            }
            let description = row.description.replace(PROGRAM, program);
            for (i, line) in description.lines().enumerate() {
                out.push('\n');
                if i == 0 && !alone {
                    out.push_str(&" ".repeat(HELP_INDENT));
                    out.push_str(&style.literal(row.literal));
                    out.push_str(row.placeholder);
                    out.push_str(&" ".repeat(column - cell_width));
                } else {
                    out.push_str(&" ".repeat(column));
                }
                out.push_str(line);
            }
        }
    }
    out
}

/// The `Usage:` block alone — the page's forms, no title or sections, each
/// naming the command `program`.
fn usage_block(doc: &HelpDoc, style: HelpStyle, program: &str) -> String {
    let mut out = String::new();
    for (i, (literal, rest)) in doc.usage.iter().enumerate() {
        if i == 0 {
            out.push_str(&style.heading("Usage:"));
            out.push(' ');
        } else {
            out.push('\n');
            out.push_str(USAGE_CONTINUATION);
        }
        out.push_str(&style.literal(&literal.replace(PROGRAM, program)));
        out.push_str(rest);
    }
    out
}

/// The trailer under a grammar error, clap's shape: `error: {message}`, the
/// page's `Usage:` block naming the command `program` (as in [`help`]), and
/// where the rest is. The message is printed as given: it quotes what the
/// user typed. Printed to stderr with exit 2 by the boundary; the `error:`
/// lead is bold red under `Ansi`.
#[must_use]
pub fn usage_error(page: HelpPage, message: &str, style: HelpStyle, program: &str) -> String {
    format!(
        "{} {message}\n\n{}\n\nFor more information, try '--help'.",
        style.error("error:"),
        usage_block(page.doc(), style, program)
    )
}

/// Whether a terminal may be coloured, given the two environment variables
/// that say otherwise: `NO_COLOR` set to anything non-empty
/// (<https://no-color.org>) or `TERM=dumb`. The boundary ANDs this with
/// whether the stream is actually a terminal — a pipe gets [`HelpStyle::Plain`]
/// without being asked.
#[must_use]
pub fn colour_enabled(no_color: Option<&str>, term: Option<&str>) -> bool {
    no_color.is_none_or(str::is_empty) && term != Some("dumb")
}

// ===== the argument grammar (docs/cli/cli.md) =====

/// Parse the process arguments (without `argv[0]`). Usage errors — unknown
/// flags, a second positional, a blank prompt, a value on `--continue`,
/// more than one session flag, a prompt with the bare picker, a flag given
/// twice, a headless-only flag without `-p` — come back as `Err(message)`;
/// the boundary prints [`usage_error`] to stderr and exits 2.
/// `--help`/`--version` win wherever they appear before a `--` (so
/// `--resume --help` prints help rather than eating `--help` as an id);
/// `--resume`'s id may be the next argument or `=`-attached, and a
/// following `-`-leading argument is never taken as an id. Every
/// value-taking flag (`--output-format`, `--max-turns`,
/// `--permission-mode`, `-C`/`--cwd`, and the four system prompt flags —
/// `--system-prompt`, `--append-system-prompt` and their `-file` forms,
/// `docs/context/system-prompt.md`) reads its value the same way. The
/// one positional is the `[PROMPT]`, anywhere among the flags; `--` ends
/// the flags so a dash-leading prompt is reachable.
pub fn parse<I>(args: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = String>,
{
    let mut start: Option<SessionStart> = None;
    let mut prompt: Option<String> = None;
    // The headless switch and its companions (docs/cli/headless.md), each
    // allowed once.
    let mut print: Option<()> = None;
    let mut output_format: Option<OutputFormat> = None;
    let mut max_turns: Option<NonZeroUsize> = None;
    let mut verbose: Option<()> = None;
    let mut permission_mode: Option<PermissionMode> = None;
    let mut cwd: Option<PathBuf> = None;
    // The system prompt flags (docs/context/system-prompt.md): each slot per flag,
    // so a pair given together is reported as such after the loop.
    let mut system_prompt: Option<SystemText> = None;
    let mut system_prompt_file: Option<SystemText> = None;
    let mut append_system_prompt: Option<SystemText> = None;
    let mut append_system_prompt_file: Option<SystemText> = None;
    let mut args = args.into_iter().peekable();
    // `mcp` routes as the FIRST argument only (docs/cli/mcp-cli.md) — anywhere
    // else it is a prompt like any other word, so the session grammar is
    // untouched.
    if args.peek().is_some_and(|first| first == "mcp") {
        args.next();
        return parse_mcp(args).map(Cli::Mcp);
    }
    // `plugin` routes the same way (docs/extensions/plugins.md *From a shell*).
    if args.peek().is_some_and(|first| first == "plugin") {
        args.next();
        return parse_plugin(args).map(Cli::Plugin);
    }
    // `update` routes the same way (docs/distribution/update.md), and takes nothing: a
    // flag or a word after it is a mistake to report, not a prompt to run.
    if args.peek().is_some_and(|first| first == "update") {
        args.next();
        return match args.next() {
            None => Ok(Cli::Update),
            Some(extra) => Err(format!("update takes no arguments (got '{extra}')")),
        };
    }
    // Only the explicit install command writes Herdr Desktop's profile.
    if args.peek().is_some_and(|first| first == "herdr") {
        args.next();
        return match (args.next().as_deref(), args.next()) {
            (Some("install"), None) => Ok(Cli::HerdrInstall),
            (None | Some("-h" | "--help"), None) => Ok(Cli::Help),
            _ => Err("expected 'herdr install' with no further arguments".into()),
        };
    }
    while let Some(arg) = args.next() {
        if arg == "--" {
            // The flags end here: what follows is the prompt — and exactly
            // one argument of it.
            for rest in args.by_ref() {
                take_prompt(&mut prompt, rest)?;
            }
            break;
        }
        if !is_flag(&arg) {
            take_prompt(&mut prompt, arg)?;
            continue;
        }
        // `--flag=value` splits here; a bare flag carries no value.
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) => (flag.to_string(), Some(value.to_string())),
            None => (arg.clone(), None),
        };
        let picked = match flag.as_str() {
            "--help" | "-h" => return Ok(Cli::Help),
            "--version" | "-V" => return Ok(Cli::Version),
            "--continue" | "-c" => {
                if value.is_some() {
                    return Err(format!("{flag} takes no value"));
                }
                SessionStart::Continue
            }
            "--resume" | "-r" => {
                // The id is the attached value, else the next argument —
                // unless that argument is itself a flag. An explicitly
                // empty attached value (`--resume=`) is bare and never goes
                // hunting for the next argument. Otherwise greedy, like
                // Claude Code's: `--resume "fix the bug"` names a session,
                // not a prompt.
                let id = match value {
                    Some(id) if !id.is_empty() => Some(id),
                    Some(_) => None,
                    None => args.next_if(|next| !next.starts_with('-')),
                };
                SessionStart::Resume(id)
            }
            "--print" | "-p" => {
                if value.is_some() {
                    return Err(format!("{flag} takes no value"));
                }
                set_once(&mut print, (), "--print")?;
                continue;
            }
            "--verbose" => {
                if value.is_some() {
                    return Err(format!("{flag} takes no value"));
                }
                set_once(&mut verbose, (), "--verbose")?;
                continue;
            }
            "--output-format" => {
                let raw = flag_value(&flag, value, &mut args)?;
                let format = OutputFormat::parse(&raw).ok_or_else(|| {
                    format!("invalid --output-format \"{raw}\" (use text, json or stream-json)")
                })?;
                set_once(&mut output_format, format, "--output-format")?;
                continue;
            }
            "--max-turns" => {
                let raw = flag_value(&flag, value, &mut args)?;
                let turns = raw
                    .parse::<usize>()
                    .ok()
                    .and_then(NonZeroUsize::new)
                    .ok_or_else(|| {
                        format!(
                            "--max-turns needs a number of model replies above 0, not \"{raw}\""
                        )
                    })?;
                set_once(&mut max_turns, turns, "--max-turns")?;
                continue;
            }
            "--permission-mode" => {
                let raw = flag_value(&flag, value, &mut args)?;
                let mode = PermissionMode::parse(&raw).ok_or_else(|| {
                    format!(
                        "invalid --permission-mode \"{raw}\" (use manual, edit, auto or master)"
                    )
                })?;
                set_once(&mut permission_mode, mode, "--permission-mode")?;
                continue;
            }
            "--cwd" | "-C" => {
                let dir = flag_value(&flag, value, &mut args)?;
                set_once(&mut cwd, PathBuf::from(dir), "--cwd")?;
                continue;
            }
            "--system-prompt" | "--append-system-prompt" => {
                let text = SystemText::Inline(text_value(&flag, value, &mut args)?);
                let slot = if flag == "--system-prompt" {
                    &mut system_prompt
                } else {
                    &mut append_system_prompt
                };
                set_once(slot, text, &flag)?;
                continue;
            }
            "--system-prompt-file" | "--append-system-prompt-file" => {
                let path = SystemText::File(PathBuf::from(flag_value(&flag, value, &mut args)?));
                let slot = if flag == "--system-prompt-file" {
                    &mut system_prompt_file
                } else {
                    &mut append_system_prompt_file
                };
                set_once(slot, path, &flag)?;
                continue;
            }
            _ => return Err(format!("unrecognized argument: {arg}")),
        };
        if start.replace(picked).is_some() {
            return Err("pass at most one of --continue / --resume".to_string());
        }
    }
    let start = start.unwrap_or(SessionStart::Fresh);
    let system_prompt = one_of(
        system_prompt,
        system_prompt_file,
        "pass at most one of --system-prompt / --system-prompt-file",
    )?;
    let append_system_prompt = one_of(
        append_system_prompt,
        append_system_prompt_file,
        "pass at most one of --append-system-prompt / --append-system-prompt-file",
    )?;
    // The headless run's own flags mean nothing with a screen
    // (docs/cli/headless.md): refused rather than silently ignored.
    let print = match print {
        Some(()) => Some(PrintOptions {
            output_format: output_format.unwrap_or_default(),
            max_turns,
            verbose: verbose.is_some(),
        }),
        None => {
            if output_format.is_some() {
                return Err("--output-format needs --print (-p)".to_string());
            }
            if max_turns.is_some() {
                return Err("--max-turns needs --print (-p)".to_string());
            }
            if verbose.is_some() {
                return Err("--verbose needs --print (-p)".to_string());
            }
            None
        }
    };
    // The picker is a screen: a headless run has to name the session it
    // continues (docs/cli/headless.md).
    if print.is_some() && start == SessionStart::Resume(None) {
        return Err(
            "--print can't open the session picker: name the session with --resume <ID>, \
             or use --continue"
                .to_string(),
        );
    }
    // The picker is interactive and dismissable: a prompt parked behind it
    // would either start a fresh conversation on Esc or have to be dropped,
    // so the grammar says no up front (docs/cli/cli.md).
    if prompt.is_some() && start == SessionStart::Resume(None) {
        return Err(
            "--resume needs a session id to send a prompt into (or use --continue)".to_string(),
        );
    }
    Ok(Cli::Session(SessionArgs {
        start,
        prompt,
        cwd,
        permission_mode,
        print,
        system_prompt,
        append_system_prompt,
    }))
}

/// The one of a pair of flags that was given, refusing both.
fn one_of<T>(a: Option<T>, b: Option<T>, both: &str) -> Result<Option<T>, String> {
    match (a, b) {
        (Some(_), Some(_)) => Err(both.to_string()),
        (a, b) => Ok(a.or(b)),
    }
}

/// A system prompt text flag's value (`docs/context/system-prompt.md`): read like
/// [`flag_value`]'s, but a blank one is missing too — an empty string is what
/// a shell passes for an unset variable — and a dash-leading next argument
/// is refused with the way to pass one, since a Markdown list starts with a
/// dash. Never taking it was the point: `--system-prompt -p "fix it"` must
/// not run on a system prompt of `-p`.
fn text_value<I>(
    flag: &str,
    value: Option<String>,
    args: &mut std::iter::Peekable<I>,
) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    if value.is_none() && args.peek().is_some_and(|next| next.starts_with('-')) {
        return Err(format!(
            "{flag} needs a value (attach text that starts with a dash: {flag}=\"-…\")"
        ));
    }
    let text = match value {
        Some(text) => text,
        None => args.next().unwrap_or_default(),
    };
    if text.trim().is_empty() {
        return Err(format!("{flag} needs a value"));
    }
    Ok(text)
}

/// Fill a flag's slot, refusing a second time — clap's rule for a
/// single-value argument. `name` is the flag's long form, whichever spelling
/// was typed.
fn set_once<T>(slot: &mut Option<T>, value: T, name: &str) -> Result<(), String> {
    if slot.replace(value).is_some() {
        return Err(format!("{name} was given more than once"));
    }
    Ok(())
}

/// A flag is a dash plus something; a lone `-` is a positional.
fn is_flag(arg: &str) -> bool {
    arg.starts_with('-') && arg.len() > 1
}

/// Take `arg` as the `[PROMPT]`: the one positional, non-blank. A second
/// one is refused by name with the quoting hint — never joined, since
/// `alter-zero write a -c program` would otherwise read `-c` as
/// `--continue` and lose a word of the prompt (Claude Code errors here too).
fn take_prompt(slot: &mut Option<String>, arg: String) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!(
            "unexpected argument: {arg} (quote the prompt so the shell passes it as one argument)"
        ));
    }
    if arg.trim().is_empty() {
        return Err("the prompt is empty".to_string());
    }
    *slot = Some(arg);
    Ok(())
}

/// Parse the arguments after a leading `mcp` (`docs/cli/mcp-cli.md`). Usage
/// errors come back as `Err(message)` exactly like [`parse`]'s; the boundary
/// prints [`usage_error`]'s trailer for the [`HelpPage::Mcp`] page to stderr
/// and exits 2.
fn parse_mcp<I>(mut args: std::iter::Peekable<I>) -> Result<McpCli, String>
where
    I: Iterator<Item = String>,
{
    let Some(sub) = args.next() else {
        return Err("mcp needs a subcommand: add, add-json, remove, get, list".to_string());
    };
    match sub.as_str() {
        "--help" | "-h" => Ok(McpCli::Help),
        "add" => parse_mcp_add(args),
        "add-json" => {
            let mut client_secret = false;
            let args = args.filter(|arg| {
                let switch = arg == "--client-secret";
                client_secret |= switch;
                !switch
            });
            let Some(mut positionals) = plain_arguments(args)? else {
                return Ok(McpCli::Help);
            };
            if let Some(extra) = positionals.get(2) {
                return Err(format!("unrecognized argument: {extra}"));
            }
            let (Some(name), Some(json)) = (
                (!positionals.is_empty()).then(|| positionals.remove(0)),
                (!positionals.is_empty()).then(|| positionals.remove(0)),
            ) else {
                return Err("mcp add-json needs a server name and its JSON entry".to_string());
            };
            mcp::validate_server_name(&name)?;
            let config =
                mcp::parse_server_entry(&json).map_err(|e| format!("invalid server JSON: {e}"))?;
            if client_secret
                && config
                    .oauth()
                    .and_then(|oauth| oauth.client_id.as_ref())
                    .is_none()
            {
                return Err(
                    "--client-secret needs the entry's oauth.clientId to keep a secret for"
                        .to_string(),
                );
            }
            Ok(McpCli::Add {
                name,
                config,
                client_secret,
            })
        }
        "remove" | "get" => {
            let Some(positionals) = plain_arguments(args)? else {
                return Ok(McpCli::Help);
            };
            if let Some(extra) = positionals.get(1) {
                return Err(format!("unrecognized argument: {extra}"));
            }
            let Some(name) = positionals.into_iter().next() else {
                return Err(format!("mcp {sub} needs a server name"));
            };
            Ok(if sub == "remove" {
                McpCli::Remove { name }
            } else {
                McpCli::Get { name }
            })
        }
        "list" => {
            let Some(positionals) = plain_arguments(args)? else {
                return Ok(McpCli::Help);
            };
            if let Some(extra) = positionals.first() {
                return Err(format!("unrecognized argument: {extra}"));
            }
            Ok(McpCli::List)
        }
        other => Err(format!(
            "unrecognized mcp command: {other} (use add, add-json, remove, get or list)"
        )),
    }
}

/// Parse the arguments after a leading `plugin` (`docs/extensions/plugins.md` *From a
/// shell*): Claude Code's verbs, with codex's `rm` and an `upgrade` beside
/// them. Usage errors come back as `Err(message)` like [`parse`]'s; the
/// boundary prints them over the [`HelpPage::Plugin`] usage and exits 2.
fn parse_plugin<I>(mut args: std::iter::Peekable<I>) -> Result<PluginCli, String>
where
    I: Iterator<Item = String>,
{
    const COMMANDS: &str = "install, uninstall, update, enable, disable, list or marketplace";
    let Some(sub) = args.next() else {
        return Err(format!("plugin needs a command: {COMMANDS}"));
    };
    let needs = |what: &str| format!("plugin {sub} needs {what}");
    let plugin_arg = "a plugin: <plugin>[@<marketplace>]";
    match sub.as_str() {
        "--help" | "-h" => Ok(PluginCli::Help),
        "install" | "add" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(None) => return Err(needs(plugin_arg)),
            Some(Some(plugin)) => PluginCli::Install { plugin },
        }),
        "uninstall" | "remove" | "rm" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(None) => return Err(needs(plugin_arg)),
            Some(Some(plugin)) => PluginCli::Uninstall { plugin },
        }),
        "update" | "upgrade" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(plugin) => PluginCli::Update { plugin },
        }),
        "enable" | "disable" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(None) => return Err(needs(plugin_arg)),
            Some(Some(plugin)) if sub == "enable" => PluginCli::Enable { plugin },
            Some(Some(plugin)) => PluginCli::Disable { plugin },
        }),
        "list" => {
            let mut available = false;
            for arg in args {
                match arg.as_str() {
                    "--help" | "-h" => return Ok(PluginCli::Help),
                    "--available" => available = true,
                    _ => return Err(format!("unrecognized argument: {arg}")),
                }
            }
            Ok(PluginCli::List { available })
        }
        "marketplace" => parse_plugin_marketplace(args),
        other => Err(format!(
            "unrecognized plugin command: {other} (use {COMMANDS})"
        )),
    }
}

/// `plugin marketplace …`'s own verbs.
fn parse_plugin_marketplace<I>(mut args: std::iter::Peekable<I>) -> Result<PluginCli, String>
where
    I: Iterator<Item = String>,
{
    const COMMANDS: &str = "add, list, update or remove";
    let Some(sub) = args.next() else {
        return Err(format!("plugin marketplace needs a command: {COMMANDS}"));
    };
    let needs = |what: &str| format!("plugin marketplace {sub} needs {what}");
    match sub.as_str() {
        "--help" | "-h" => Ok(PluginCli::Help),
        "add" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(None) => {
                return Err(needs(
                    "a source: owner/repo, a git URL, or a path to a directory",
                ));
            }
            Some(Some(source)) => PluginCli::MarketplaceAdd { source },
        }),
        "list" => match single_argument(args)? {
            None => Ok(PluginCli::Help),
            Some(None) => Ok(PluginCli::MarketplaceList),
            Some(Some(extra)) => Err(format!("unrecognized argument: {extra}")),
        },
        "update" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(name) => PluginCli::MarketplaceUpdate { name },
        }),
        "remove" | "rm" => Ok(match single_argument(args)? {
            None => PluginCli::Help,
            Some(None) => return Err(needs("a marketplace name")),
            Some(Some(name)) => PluginCli::MarketplaceRemove { name },
        }),
        other => Err(format!(
            "unrecognized plugin marketplace command: {other} (use {COMMANDS})"
        )),
    }
}

/// The arguments of a command that takes at most one positional: `None`
/// for `--help`, else the positional when there is one.
fn single_argument<I>(args: I) -> Result<Option<Option<String>>, String>
where
    I: Iterator<Item = String>,
{
    let Some(positionals) = plain_arguments(args)? else {
        return Ok(None);
    };
    if let Some(extra) = positionals.get(1) {
        return Err(format!("unrecognized argument: {extra}"));
    }
    Ok(Some(positionals.into_iter().next()))
}

/// `mcp add`'s own grammar (`docs/cli/mcp-cli.md`): flags parse until the first
/// non-flag argument after the name — or a `--` — and from there everything
/// belongs to the command **verbatim** (codex's trailing capture), so a
/// child's own `-y`/`--port` flags survive with no separator needed.
fn parse_mcp_add<I>(mut args: std::iter::Peekable<I>) -> Result<McpCli, String>
where
    I: Iterator<Item = String>,
{
    let mut name: Option<String> = None;
    let mut url: Option<String> = None;
    let mut transport: Option<String> = None;
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    let mut command: Vec<String> = Vec::new();
    let mut client_id: Option<String> = None;
    let mut callback_port: Option<u16> = None;
    let mut client_secret = false;
    while let Some(arg) = args.next() {
        if arg == "--" {
            command.extend(args.by_ref());
            break;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            let (flag, value) = match arg.split_once('=') {
                Some((flag, value)) => (flag.to_string(), Some(value.to_string())),
                None => (arg.clone(), None),
            };
            match flag.as_str() {
                "--help" | "-h" => return Ok(McpCli::Help),
                "--url" => url = Some(flag_value(&flag, value, &mut args)?),
                "--transport" | "-t" => {
                    let kind = flag_value(&flag, value, &mut args)?;
                    if !matches!(kind.as_str(), "stdio" | "http" | "sse") {
                        return Err(format!(
                            "invalid transport \"{kind}\" (use stdio, http or sse)"
                        ));
                    }
                    transport = Some(kind);
                }
                "--env" | "-e" => {
                    let (key, val) = parse_env_pair(&flag_value(&flag, value, &mut args)?)?;
                    env.insert(key, val);
                }
                "--header" | "-H" => {
                    let (key, val) = parse_header_pair(&flag_value(&flag, value, &mut args)?)?;
                    headers.insert(key, val);
                }
                "--client-id" => client_id = Some(flag_value(&flag, value, &mut args)?),
                "--callback-port" => {
                    let port = flag_value(&flag, value, &mut args)?;
                    callback_port = Some(
                        port.parse::<u16>()
                            .ok()
                            .filter(|port| *port != 0)
                            .ok_or_else(|| {
                                format!("--callback-port needs a port number, not \"{port}\"")
                            })?,
                    );
                }
                "--client-secret" => {
                    if value.is_some() {
                        return Err("--client-secret takes no value: a secret on the command \
                                    line is never safe — it is read from MCP_CLIENT_SECRET, \
                                    or asked for"
                            .to_string());
                    }
                    client_secret = true;
                }
                _ => return Err(format!("unrecognized mcp add flag: {arg}")),
            }
            continue;
        }
        // A positional: the name first; the next one starts the raw command.
        if name.is_none() {
            name = Some(arg);
        } else {
            command.push(arg);
            command.extend(args.by_ref());
            break;
        }
    }
    let Some(name) = name else {
        return Err("mcp add needs a server name".to_string());
    };
    mcp::validate_server_name(&name)?;
    let mut config = build_add_config(url, transport.as_deref(), env, headers, command)?;
    if client_secret && client_id.is_none() {
        return Err("--client-secret needs --client-id, the client it belongs to".to_string());
    }
    if client_id.is_some() || callback_port.is_some() {
        let oauth = Some(mcp::OAuthClientConfig {
            client_id,
            client_secret: None,
            callback_port,
            callback_url: None,
            scopes: None,
        });
        match &mut config {
            McpServerConfig::Http { oauth: slot, .. }
            | McpServerConfig::Sse { oauth: slot, .. } => {
                *slot = oauth;
            }
            McpServerConfig::Stdio { .. } => {
                return Err(
                    "--client-id and --callback-port are for a remote (http/sse) server"
                        .to_string(),
                );
            }
        }
    }
    Ok(McpCli::Add {
        name,
        config,
        client_secret,
    })
}

/// A value-taking `mcp add` flag's value: the `=`-attached one, else the
/// next argument — unless that argument leads with `-`. Empty is missing
/// (`--url=` must not go hunting for the next token).
fn flag_value<I>(
    flag: &str,
    value: Option<String>,
    args: &mut std::iter::Peekable<I>,
) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    let value = match value {
        Some(value) => value,
        None => args
            .next_if(|next| !next.starts_with('-'))
            .unwrap_or_default(),
    };
    if value.is_empty() {
        return Err(format!("{flag} needs a value"));
    }
    Ok(value)
}

/// `-e KEY=VALUE`: split on the **first** `=` (`A=b=c` keeps `b=c`), the
/// key non-empty, the value free to be empty. One value per flag — the
/// variadic form is the trap that broke Claude Code's own help example.
fn parse_env_pair(raw: &str) -> Result<(String, String), String> {
    match raw.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_string(), value.to_string())),
        _ => Err(format!("invalid --env value \"{raw}\": expected KEY=VALUE")),
    }
}

/// `-H "Name: Value"`: split on the **first** `:` (a bearer token keeps its
/// own colons), both sides trimmed, the name non-empty.
fn parse_header_pair(raw: &str) -> Result<(String, String), String> {
    let err = || format!("invalid --header value \"{raw}\": expected \"Name: Value\"");
    let (name, value) = raw.split_once(':').ok_or_else(err)?;
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() {
        return Err(err());
    }
    Ok((name.to_string(), value.to_string()))
}

/// Map the collected `mcp add` pieces onto the config entry — the transport
/// comes from the **form** (`--url` vs a command), `--transport` only
/// refines it, and a bare `--url` arms the http→sse fallback (the type-less
/// `{"url": …}` entry, `docs/extensions/mcp.md`).
fn build_add_config(
    url: Option<String>,
    transport: Option<&str>,
    env: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
    command: Vec<String>,
) -> Result<McpServerConfig, String> {
    match (url, command.is_empty()) {
        (Some(_), false) => Err("pass a --url or a command, not both".to_string()),
        (None, true) => Err("mcp add needs a --url or a command".to_string()),
        (Some(url), true) => {
            if !env.is_empty() {
                return Err("--env only applies to stdio servers".to_string());
            }
            match transport {
                None => Ok(McpServerConfig::Http {
                    url,
                    headers,
                    sse_fallback: true,
                    oauth: None,
                }),
                Some("http") => Ok(McpServerConfig::Http {
                    url,
                    headers,
                    sse_fallback: false,
                    oauth: None,
                }),
                Some("sse") => Ok(McpServerConfig::Sse {
                    url,
                    headers,
                    oauth: None,
                }),
                Some(other) => Err(format!("--transport {other} takes a command, not --url")),
            }
        }
        (None, false) => {
            if !headers.is_empty() {
                return Err("--header only applies to remote (http/sse) servers".to_string());
            }
            match transport {
                None | Some("stdio") => {
                    let mut parts = command.into_iter();
                    let command = parts.next().expect("non-empty checked above");
                    if command.trim().is_empty() {
                        return Err("the command cannot be empty".to_string());
                    }
                    Ok(McpServerConfig::Stdio {
                        command,
                        args: parts.collect(),
                        env,
                        cwd: None,
                    })
                }
                Some(other) => Err(format!("--transport {other} takes --url, not a command")),
            }
        }
    }
}

/// Collect a plain subcommand's positional arguments (`remove`/`get`/
/// `list`/`add-json` take no flags). `Ok(None)` means help was asked.
fn plain_arguments<I>(args: I) -> Result<Option<Vec<String>>, String>
where
    I: Iterator<Item = String>,
{
    let mut positionals = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            _ if arg.starts_with('-') && arg.len() > 1 => {
                return Err(format!("unrecognized argument: {arg}"));
            }
            _ => positionals.push(arg),
        }
    }
    Ok(Some(positionals))
}

/// The exit hint printed below the restored terminal after a quit that
/// recorded a conversation (`docs/cli/cli.md`) — exactly two lines, no indent:
///
/// ```text
/// Resume this session with:
/// alter-zero --resume 18a9f2c33d41e5b6-1a2b
/// ```
///
/// `dir` is the session's working directory when it is not the one the app
/// was launched in — after `-C`, or a `/worktree` switch — since `--resume`
/// resumes where it is run: the command then starts with `-C {dir}`
/// (`docs/sessions/worktree.md`).
#[must_use]
pub fn resume_hint(bin: &str, session_id: &str, dir: Option<&str>) -> String {
    match dir {
        Some(dir) => format!(
            "Resume this session with:\n{bin} -C {} --resume {session_id}",
            shell_word(dir)
        ),
        None => format!("Resume this session with:\n{bin} --resume {session_id}"),
    }
}

/// `text` as one POSIX shell word: as it is when every character is one a
/// shell leaves alone, else single-quoted, a `'` inside closed, escaped and
/// reopened.
fn shell_word(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// What a launch of the interface prints when it cannot start: no terminal
/// to open (cron, CI, a pipe), or one that never answered the cursor query
/// (`docs/cli/headless.md`). The cause verbatim, then print mode, which needs no
/// terminal — named, never switched to: a run in which nobody can approve
/// anything is the caller's choice to make.
///
/// ```text
/// error: could not start the interface: No such device or address (os error 6)
/// It needs a terminal; to run without one (cron, CI, a script), use print mode:
/// alter-zero -p "your prompt"
/// ```
#[must_use]
pub fn no_terminal_error(bin: &str, cause: &str) -> String {
    format!(
        "error: could not start the interface: {cause}\n\
         It needs a terminal; to run without one (cron, CI, a script), use print mode:\n\
         {bin} -p \"your prompt\""
    )
}

/// The program name the hints and the `--help` pages print — how the user
/// actually invoked us (`argv[0]`'s basename, so `az`, a renamed copy or a
/// symlinked install echoes the name that was actually run, without the
/// `.exe` Windows adds to what was typed), falling back to the canonical
/// `alter-zero` when `argv[0]` is absent or empty.
#[must_use]
pub fn bin_name(arg0: Option<&str>) -> String {
    arg0.map(std::path::Path::new)
        .and_then(std::path::Path::file_name)
        .and_then(std::ffi::OsStr::to_str)
        .map(|name| strip_exe_suffix(name, std::env::consts::EXE_SUFFIX))
        .filter(|name| !name.is_empty())
        .map_or_else(|| FULL_NAME.to_string(), str::to_string)
}

/// `name` without a trailing `suffix` — the platform's executable suffix,
/// passed in so the rule is tested on every platform — matched in any ASCII
/// case, as Windows matches it (`AZ.EXE` is `AZ`). An empty suffix strips
/// nothing.
fn strip_exe_suffix<'a>(name: &'a str, suffix: &str) -> &'a str {
    let Some(cut) = name.len().checked_sub(suffix.len()) else {
        return name;
    };
    match (name.get(..cut), name.get(cut..)) {
        (Some(stem), Some(tail)) if tail.eq_ignore_ascii_case(suffix) => stem,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse` over string literals.
    fn parsed(args: &[&str]) -> Result<Cli, String> {
        parse(args.iter().map(ToString::to_string))
    }

    // ===== parse (docs/cli/cli.md) =====

    /// A TUI run: how it starts, plus its optional `[PROMPT]`.
    fn session(start: SessionStart, prompt: Option<&str>) -> Result<Cli, String> {
        Ok(Cli::Session(SessionArgs {
            start,
            prompt: prompt.map(str::to_string),
            ..SessionArgs::default()
        }))
    }

    #[test]
    fn no_args_is_a_plain_run() {
        assert_eq!(parsed(&[]), session(SessionStart::Fresh, None));
    }

    #[test]
    fn continue_parses_long_and_short() {
        assert_eq!(
            parsed(&["--continue"]),
            session(SessionStart::Continue, None)
        );
        assert_eq!(parsed(&["-c"]), session(SessionStart::Continue, None));
    }

    #[test]
    fn bare_resume_parses_to_the_picker() {
        let picker = session(SessionStart::Resume(None), None);
        assert_eq!(parsed(&["--resume"]), picker);
        assert_eq!(parsed(&["-r"]), picker);
        // An empty attached id is bare too — `--resume=` must not go
        // hunting for a session whose id is "".
        assert_eq!(parsed(&["--resume="]), picker);
    }

    #[test]
    fn resume_takes_an_id_separate_attached_or_short() {
        let want = session(SessionStart::Resume(Some("18a9f2c3-1a2b".into())), None);
        assert_eq!(parsed(&["--resume", "18a9f2c3-1a2b"]), want);
        assert_eq!(parsed(&["--resume=18a9f2c3-1a2b"]), want);
        assert_eq!(parsed(&["-r", "18a9f2c3-1a2b"]), want);
    }

    #[test]
    fn a_following_flag_is_not_eaten_as_a_resume_id() {
        // `--resume --help` asks for help about resume, not for a session
        // literally named "--help".
        assert_eq!(parsed(&["--resume", "--help"]), Ok(Cli::Help));
    }

    #[test]
    fn help_and_version_win_wherever_they_appear() {
        assert_eq!(parsed(&["--help"]), Ok(Cli::Help));
        assert_eq!(parsed(&["-h"]), Ok(Cli::Help));
        assert_eq!(parsed(&["--version"]), Ok(Cli::Version));
        assert_eq!(parsed(&["-V"]), Ok(Cli::Version));
        assert_eq!(parsed(&["--continue", "--help"]), Ok(Cli::Help));
        assert_eq!(parsed(&["a prompt", "--version"]), Ok(Cli::Version));
    }

    #[test]
    fn unknown_flags_are_usage_errors_naming_the_culprit() {
        let err = parsed(&["--frobnicate"]).expect_err("unknown flag");
        assert!(err.contains("--frobnicate"), "{err}");
        let err = parsed(&["-x"]).expect_err("unknown short flag");
        assert!(err.contains("-x"), "{err}");
    }

    #[test]
    fn continue_takes_no_value() {
        let err = parsed(&["--continue=now"]).expect_err("a value on --continue");
        assert!(err.contains("--continue"), "{err}");
    }

    #[test]
    fn session_flags_do_not_combine() {
        assert!(parsed(&["--continue", "--resume"]).is_err());
        assert!(parsed(&["-r", "abc", "-c"]).is_err());
        assert!(parsed(&["-c", "-c"]).is_err());
    }

    // ===== the [PROMPT] shortcut (docs/cli/cli.md) =====

    #[test]
    fn a_positional_is_the_prompt_of_a_fresh_session() {
        assert_eq!(
            parsed(&["fix the failing test"]),
            session(SessionStart::Fresh, Some("fix the failing test"))
        );
        // Verbatim: a leading `!` or `/` is message text here, not the
        // composer's shell or slash grammar.
        assert_eq!(
            parsed(&["/init please"]),
            session(SessionStart::Fresh, Some("/init please"))
        );
    }

    #[test]
    fn the_prompt_rides_with_continue_and_resume_before_or_after_the_flag() {
        let id = || SessionStart::Resume(Some("18a9f2c3-1a2b".into()));
        assert_eq!(
            parsed(&["-c", "and the docs"]),
            session(SessionStart::Continue, Some("and the docs"))
        );
        assert_eq!(
            parsed(&["and the docs", "--continue"]),
            session(SessionStart::Continue, Some("and the docs"))
        );
        assert_eq!(
            parsed(&["--resume", "18a9f2c3-1a2b", "and the docs"]),
            session(id(), Some("and the docs"))
        );
        assert_eq!(
            parsed(&["and the docs", "-r", "18a9f2c3-1a2b"]),
            session(id(), Some("and the docs"))
        );
        assert_eq!(
            parsed(&["--resume=18a9f2c3-1a2b", "and the docs"]),
            session(id(), Some("and the docs"))
        );
    }

    #[test]
    fn double_dash_ends_the_flags_so_a_dash_leading_prompt_is_reachable() {
        assert_eq!(
            parsed(&["--", "-v is not a flag here"]),
            session(SessionStart::Fresh, Some("-v is not a flag here"))
        );
        assert_eq!(
            parsed(&["-c", "--", "--continue"]),
            session(SessionStart::Continue, Some("--continue"))
        );
        // Even `--help` is prose after the separator.
        assert_eq!(
            parsed(&["--", "--help"]),
            session(SessionStart::Fresh, Some("--help"))
        );
    }

    #[test]
    fn a_second_positional_is_a_usage_error_with_the_quote_hint() {
        // Never joined: `alter-zero write a -c program` would otherwise
        // read `-c` as --continue and lose a word of the prompt.
        let err = parsed(&["fix", "the bug"]).expect_err("two positionals");
        assert!(err.contains("the bug") && err.contains("quote"), "{err}");
        let err = parsed(&["--", "a", "b"]).expect_err("two after --");
        assert!(err.contains('b') && err.contains("quote"), "{err}");
        let err = parsed(&["a", "-c", "b"]).expect_err("one each side of a flag");
        assert!(err.contains("unexpected argument: b"), "{err}");
        let err = parsed(&["--resume", "id", "extra", "more"]).expect_err("trailing junk");
        assert!(err.contains("more"), "{err}");
    }

    #[test]
    fn a_blank_prompt_is_a_usage_error() {
        let err = parsed(&[""]).expect_err("empty");
        assert!(err.contains("empty"), "{err}");
        let err = parsed(&["   "]).expect_err("blank");
        assert!(err.contains("empty"), "{err}");
    }

    #[test]
    fn a_prompt_with_the_bare_picker_is_refused() {
        let err = parsed(&["fix it", "--resume"]).expect_err("picker + prompt");
        assert!(
            err.contains("--resume") && err.contains("session id") && err.contains("--continue"),
            "{err}"
        );
        let err = parsed(&["--resume=", "fix it"]).expect_err("picker + prompt");
        assert!(err.contains("--resume"), "{err}");
    }

    #[test]
    fn resume_still_takes_the_next_argument_as_its_id_greedily() {
        // Claude Code's rule: `--resume "fix the bug"` looks "fix the bug"
        // up as an id (and fails at resolution) rather than guessing it was
        // a prompt — the prompt for a reopened session names the session
        // first.
        assert_eq!(
            parsed(&["--resume", "fix the bug"]),
            session(SessionStart::Resume(Some("fix the bug".into())), None)
        );
    }

    // ===== headless mode (docs/cli/headless.md) =====

    /// A run with these arguments.
    fn run(args: SessionArgs) -> Result<Cli, String> {
        Ok(Cli::Session(args))
    }

    /// A headless run of `prompt` with `options`.
    fn printed(prompt: Option<&str>, options: PrintOptions) -> Result<Cli, String> {
        run(SessionArgs {
            prompt: prompt.map(str::to_string),
            print: Some(options),
            ..SessionArgs::default()
        })
    }

    #[test]
    fn print_runs_the_prompt_headless_in_text_by_default() {
        let want = printed(Some("Reply with OK"), PrintOptions::default());
        assert_eq!(parsed(&["-p", "Reply with OK"]), want);
        assert_eq!(parsed(&["--print", "Reply with OK"]), want);
        // A switch, not a value-taker: the prompt may come first too.
        assert_eq!(parsed(&["Reply with OK", "-p"]), want);
        assert_eq!(
            PrintOptions::default().output_format,
            OutputFormat::Text,
            "text is the default format"
        );
    }

    #[test]
    fn print_without_a_prompt_leaves_it_to_stdin() {
        assert_eq!(parsed(&["-p"]), printed(None, PrintOptions::default()));
        // A lone `-` is a positional the boundary reads as "stdin".
        assert_eq!(
            parsed(&["-p", "-"]),
            printed(Some("-"), PrintOptions::default())
        );
    }

    #[test]
    fn print_takes_no_value() {
        let err = parsed(&["--print=yes", "x"]).expect_err("a value on --print");
        assert!(err.contains("--print") && err.contains("no value"), "{err}");
    }

    #[test]
    fn verbose_turns_on_the_step_log_of_a_print_run() {
        let verbose = printed(
            Some("x"),
            PrintOptions {
                verbose: true,
                ..PrintOptions::default()
            },
        );
        assert_eq!(parsed(&["-p", "--verbose", "x"]), verbose);
        assert_eq!(parsed(&["x", "--verbose", "-p"]), verbose);
        // Quiet unless asked.
        assert_eq!(
            parsed(&["-p", "x"]),
            printed(Some("x"), PrintOptions::default())
        );
        let err = parsed(&["--verbose=yes", "-p", "x"]).expect_err("a value");
        assert!(
            err.contains("--verbose") && err.contains("no value"),
            "{err}"
        );
        let err = parsed(&["-p", "--verbose", "--verbose", "x"]).expect_err("twice");
        assert!(err.contains("more than once"), "{err}");
    }

    #[test]
    fn output_format_takes_every_format_separate_or_attached() {
        for format in OutputFormat::ALL {
            let want = printed(
                Some("x"),
                PrintOptions {
                    output_format: format,
                    ..PrintOptions::default()
                },
            );
            assert_eq!(
                parsed(&["-p", "--output-format", format.label(), "x"]),
                want
            );
            let attached = format!("--output-format={}", format.label());
            assert_eq!(parsed(&["x", &attached, "-p"]), want);
        }
    }

    #[test]
    fn an_unknown_output_format_names_the_choices() {
        let err = parsed(&["-p", "--output-format", "xml", "x"]).expect_err("xml");
        assert!(
            err.contains("\"xml\"") && err.contains("text, json or stream-json"),
            "{err}"
        );
    }

    #[test]
    fn a_value_flag_with_no_value_is_a_usage_error() {
        for args in [
            &["-p", "--output-format"][..],
            &["-p", "--output-format="],
            &["-p", "--output-format", "--max-turns", "3"],
            &["-p", "--max-turns"],
            &["--permission-mode"],
            &["-C"],
            &["--cwd="],
        ] {
            let err = parsed(args).expect_err("a missing value");
            assert!(err.contains("needs a value"), "{args:?}: {err}");
        }
    }

    #[test]
    fn max_turns_takes_a_positive_count() {
        let want = |n: usize| {
            printed(
                Some("x"),
                PrintOptions {
                    max_turns: NonZeroUsize::new(n),
                    ..PrintOptions::default()
                },
            )
        };
        assert_eq!(parsed(&["-p", "--max-turns", "5", "x"]), want(5));
        assert_eq!(parsed(&["-p", "--max-turns=12", "x"]), want(12));
    }

    #[test]
    fn max_turns_refuses_zero_and_anything_but_a_count() {
        for value in ["0", "many", "2.5", "-3"] {
            let attached = format!("--max-turns={value}");
            let err = parsed(&["-p", &attached, "x"]).expect_err("not a count");
            assert!(
                err.contains("--max-turns") && err.contains(value),
                "{value}: {err}"
            );
        }
    }

    #[test]
    fn the_print_only_flags_need_print() {
        for args in [
            &["--output-format", "json", "x"][..],
            &["--max-turns", "3", "x"],
            &["-c", "--output-format=stream-json"],
            &["--verbose", "x"],
        ] {
            let err = parsed(args).expect_err("a headless flag without -p");
            assert!(err.contains("needs --print"), "{args:?}: {err}");
        }
    }

    #[test]
    fn permission_mode_seeds_either_kind_of_run() {
        for mode in [
            PermissionMode::Manual,
            PermissionMode::Edit,
            PermissionMode::Auto,
            PermissionMode::Master,
        ] {
            assert_eq!(
                parsed(&["--permission-mode", mode.label()]),
                run(SessionArgs {
                    permission_mode: Some(mode),
                    ..SessionArgs::default()
                })
            );
            let attached = format!("--permission-mode={}", mode.label());
            assert_eq!(
                parsed(&["-p", &attached, "x"]),
                run(SessionArgs {
                    prompt: Some("x".into()),
                    permission_mode: Some(mode),
                    print: Some(PrintOptions::default()),
                    ..SessionArgs::default()
                })
            );
        }
    }

    #[test]
    fn an_unknown_permission_mode_names_the_choices() {
        let err = parsed(&["--permission-mode", "yolo"]).expect_err("yolo");
        assert!(
            err.contains("\"yolo\"") && err.contains("manual, edit, auto or master"),
            "{err}"
        );
    }

    #[test]
    fn cwd_takes_a_directory_short_long_or_attached_in_either_run() {
        let want = |print: Option<PrintOptions>| {
            run(SessionArgs {
                cwd: Some(PathBuf::from("/srv/repo")),
                print,
                ..SessionArgs::default()
            })
        };
        assert_eq!(parsed(&["-C", "/srv/repo"]), want(None));
        assert_eq!(parsed(&["--cwd", "/srv/repo"]), want(None));
        assert_eq!(parsed(&["--cwd=/srv/repo"]), want(None));
        assert_eq!(
            parsed(&["-p", "-C", "/srv/repo"]),
            want(Some(PrintOptions::default()))
        );
        // `-C` is the directory; `-c` is still --continue.
        assert_eq!(
            parsed(&["-c", "-C", "/srv/repo"]),
            run(SessionArgs {
                start: SessionStart::Continue,
                cwd: Some(PathBuf::from("/srv/repo")),
                ..SessionArgs::default()
            })
        );
    }

    // ===== the system prompt flags (docs/context/system-prompt.md) =====

    fn inline(text: &str) -> Option<SystemText> {
        Some(SystemText::Inline(text.to_string()))
    }

    fn file(path: &str) -> Option<SystemText> {
        Some(SystemText::File(PathBuf::from(path)))
    }

    #[test]
    fn the_system_prompt_flags_parse_separate_and_attached_in_either_run() {
        for (flag, text, replace) in [
            ("--system-prompt", true, true),
            ("--system-prompt-file", false, true),
            ("--append-system-prompt", true, false),
            ("--append-system-prompt-file", false, false),
        ] {
            let value = if text {
                inline("be brief")
            } else {
                file("be brief")
            };
            let want = |print: Option<PrintOptions>, prompt: Option<&str>| {
                let mut args = SessionArgs {
                    print,
                    prompt: prompt.map(str::to_string),
                    ..SessionArgs::default()
                };
                if replace {
                    args.system_prompt = value.clone();
                } else {
                    args.append_system_prompt = value.clone();
                }
                run(args)
            };
            let attached = format!("{flag}=be brief");
            assert_eq!(parsed(&[flag, "be brief"]), want(None, None), "{flag}");
            assert_eq!(parsed(&[&attached]), want(None, None), "{flag}");
            assert_eq!(
                parsed(&["-p", flag, "be brief", "fix it"]),
                want(Some(PrintOptions::default()), Some("fix it")),
                "{flag}"
            );
            assert_eq!(
                parsed(&["fix it", &attached, "-p"]),
                want(Some(PrintOptions::default()), Some("fix it")),
                "{flag}"
            );
            assert_eq!(
                parsed(&["fix it", flag, "be brief"]),
                want(None, Some("fix it")),
                "{flag}"
            );
        }
    }

    #[test]
    fn the_system_prompt_flags_sit_beside_continue() {
        assert_eq!(
            parsed(&["--continue", "--append-system-prompt", "In French."]),
            run(SessionArgs {
                start: SessionStart::Continue,
                append_system_prompt: inline("In French."),
                ..SessionArgs::default()
            })
        );
        assert_eq!(
            parsed(&["--system-prompt-file=rules.md", "-c", "and the docs"]),
            run(SessionArgs {
                start: SessionStart::Continue,
                prompt: Some("and the docs".into()),
                system_prompt: file("rules.md"),
                ..SessionArgs::default()
            })
        );
    }

    #[test]
    fn a_replacement_and_an_append_combine() {
        assert_eq!(
            parsed(&[
                "--system-prompt-file",
                "prompts/reviewer.md",
                "--append-system-prompt",
                "Be brief."
            ]),
            run(SessionArgs {
                system_prompt: file("prompts/reviewer.md"),
                append_system_prompt: inline("Be brief."),
                ..SessionArgs::default()
            })
        );
        assert_eq!(
            parsed(&["--append-system-prompt-file=a.md", "--system-prompt=R"]),
            run(SessionArgs {
                system_prompt: inline("R"),
                append_system_prompt: file("a.md"),
                ..SessionArgs::default()
            })
        );
    }

    #[test]
    fn each_system_prompt_pair_is_exclusive() {
        for args in [
            &["--system-prompt", "a", "--system-prompt-file", "b"][..],
            &["--system-prompt-file=b", "--system-prompt=a"],
        ] {
            assert_eq!(
                parsed(args),
                Err("pass at most one of --system-prompt / --system-prompt-file".to_string()),
                "{args:?}"
            );
        }
        for args in [
            &[
                "--append-system-prompt",
                "a",
                "--append-system-prompt-file",
                "b",
            ][..],
            &[
                "--append-system-prompt-file=b",
                "-p",
                "--append-system-prompt=a",
            ],
        ] {
            assert_eq!(
                parsed(args),
                Err(
                    "pass at most one of --append-system-prompt / --append-system-prompt-file"
                        .to_string()
                ),
                "{args:?}"
            );
        }
    }

    #[test]
    fn a_system_prompt_flag_given_twice_is_refused() {
        for flag in [
            "--system-prompt",
            "--system-prompt-file",
            "--append-system-prompt",
            "--append-system-prompt-file",
        ] {
            let attached = format!("{flag}=b");
            assert_eq!(
                parsed(&[flag, "a", &attached]),
                Err(format!("{flag} was given more than once")),
                "{flag}"
            );
        }
    }

    #[test]
    fn a_system_prompt_flag_with_no_value_needs_one() {
        for flag in [
            "--system-prompt",
            "--system-prompt-file",
            "--append-system-prompt",
            "--append-system-prompt-file",
        ] {
            let want = Err(format!("{flag} needs a value"));
            assert_eq!(parsed(&[flag]), want, "{flag}");
            let attached = format!("{flag}=");
            assert_eq!(parsed(&[&attached]), want, "{flag}");
        }
    }

    #[test]
    fn a_blank_system_prompt_text_is_refused() {
        for flag in ["--system-prompt", "--append-system-prompt"] {
            let want = Err(format!("{flag} needs a value"));
            for blank in ["", "   "] {
                assert_eq!(parsed(&[flag, blank]), want, "{flag} {blank:?}");
                let attached = format!("{flag}={blank}");
                assert_eq!(parsed(&[&attached]), want, "{attached:?}");
            }
        }
    }

    #[test]
    fn a_dash_leading_next_argument_is_refused_with_the_attach_hint() {
        assert_eq!(
            parsed(&["--append-system-prompt", "- a list item"]),
            Err(
                "--append-system-prompt needs a value (attach text that starts with a dash: \
                 --append-system-prompt=\"-…\")"
                    .to_string()
            )
        );
        // `-p` is never taken as a system prompt.
        assert_eq!(
            parsed(&["--system-prompt", "-p", "fix it"]),
            Err(
                "--system-prompt needs a value (attach text that starts with a dash: \
                 --system-prompt=\"-…\")"
                    .to_string()
            )
        );
        // Attached, a dash-leading text is the text, verbatim.
        assert_eq!(
            parsed(&["--system-prompt=- a list"]),
            run(SessionArgs {
                system_prompt: inline("- a list"),
                ..SessionArgs::default()
            })
        );
        // The file flags say only that the value is missing.
        assert_eq!(
            parsed(&["--system-prompt-file", "-p"]),
            Err("--system-prompt-file needs a value".to_string())
        );
    }

    #[test]
    fn a_system_prompt_file_is_its_text_verbatim() {
        let path = Path::new("prompts/x.md");
        let text = "  You review code.\n\n- one\n";
        assert_eq!(
            system_prompt_file_text("--system-prompt-file", path, text.as_bytes().to_vec()),
            Ok(text.to_string())
        );
        // Exactly at the cap is fine.
        let at_cap = vec![b'a'; SYSTEM_PROMPT_FILE_MAX_BYTES];
        assert_eq!(
            system_prompt_file_text("--system-prompt-file", path, at_cap).map(|text| text.len()),
            Ok(SYSTEM_PROMPT_FILE_MAX_BYTES)
        );
    }

    #[test]
    fn a_system_prompt_file_over_the_cap_is_refused() {
        let path = Path::new("prompts/x.md");
        // One byte over — and a cut that would land mid-character still
        // reports the size, not the encoding.
        let mut over = vec![b'a'; SYSTEM_PROMPT_FILE_MAX_BYTES - 1];
        over.extend_from_slice("é".as_bytes());
        assert_eq!(over.len(), SYSTEM_PROMPT_FILE_MAX_BYTES + 1);
        assert_eq!(
            system_prompt_file_text("--system-prompt-file", path, over),
            Err("--system-prompt-file prompts/x.md is larger than 1 MiB".to_string())
        );
    }

    #[test]
    fn a_system_prompt_file_that_is_not_utf8_or_blank_is_refused() {
        let path = Path::new("prompts/x.md");
        assert_eq!(
            system_prompt_file_text("--append-system-prompt-file", path, vec![0xff, 0xfe, b'a']),
            Err("--append-system-prompt-file prompts/x.md is not UTF-8 text".to_string())
        );
        for blank in ["", " \n\t\n"] {
            assert_eq!(
                system_prompt_file_text("--system-prompt-file", path, blank.as_bytes().to_vec()),
                Err("--system-prompt-file prompts/x.md is empty".to_string()),
                "{blank:?}"
            );
        }
    }

    #[test]
    fn a_system_prompt_file_loses_its_byte_order_mark() {
        // The mark an editor writes ahead of UTF-8 is the file's encoding,
        // not its text: it would be the prompt's first character otherwise,
        // and a file holding nothing else would not read as empty.
        let path = Path::new("prompts/x.md");
        assert_eq!(
            system_prompt_file_text(
                "--system-prompt-file",
                path,
                b"\xEF\xBB\xBFYou review code.\n".to_vec()
            ),
            Ok("You review code.\n".to_string())
        );
        assert_eq!(
            system_prompt_file_text("--system-prompt-file", path, b"\xEF\xBB\xBF \n".to_vec()),
            Err("--system-prompt-file prompts/x.md is empty".to_string())
        );
    }

    #[test]
    fn an_unreadable_system_prompt_file_names_the_flag_the_path_and_the_cause() {
        assert_eq!(
            system_prompt_file_unreadable(
                "--system-prompt-file",
                Path::new("prompts/x.md"),
                "No such file or directory (os error 2)"
            ),
            "Cannot read --system-prompt-file prompts/x.md: No such file or directory (os error 2)"
        );
    }

    #[test]
    fn a_flag_given_twice_is_a_usage_error() {
        for args in [
            &["-p", "-p", "x"][..],
            &["-p", "--print", "x"],
            &["-C", "a", "--cwd", "b"],
            &["--permission-mode", "auto", "--permission-mode=master"],
            &["-p", "--output-format", "json", "--output-format", "text"],
            &["-p", "--max-turns", "1", "--max-turns=2"],
        ] {
            let err = parsed(args).expect_err("twice");
            assert!(err.contains("more than once"), "{args:?}: {err}");
        }
    }

    #[test]
    fn print_with_the_bare_picker_is_refused() {
        for args in [&["-p", "--resume"][..], &["-r", "-p"], &["--resume=", "-p"]] {
            let err = parsed(args).expect_err("the picker headless");
            assert!(
                err.contains("--resume") && err.contains("--continue"),
                "{args:?}: {err}"
            );
        }
    }

    #[test]
    fn print_sends_the_prompt_into_a_continued_or_resumed_session() {
        assert_eq!(
            parsed(&["-p", "-c", "and the docs"]),
            run(SessionArgs {
                start: SessionStart::Continue,
                prompt: Some("and the docs".into()),
                print: Some(PrintOptions::default()),
                ..SessionArgs::default()
            })
        );
        assert_eq!(
            parsed(&["--resume", "18a9f2c3-1a2b", "-p"]),
            run(SessionArgs {
                start: SessionStart::Resume(Some("18a9f2c3-1a2b".into())),
                print: Some(PrintOptions::default()),
                ..SessionArgs::default()
            })
        );
    }

    // ===== the exit hint (docs/cli/cli.md) =====

    #[test]
    fn resume_hint_is_the_two_line_command() {
        assert_eq!(
            resume_hint("alter-zero", "18a9f2c3-1a2b", None),
            "Resume this session with:\nalter-zero --resume 18a9f2c3-1a2b",
        );
    }

    #[test]
    fn resume_hint_names_a_directory_the_shell_is_not_in() {
        // After `-C` or a `/worktree` switch the shell is still where the
        // app was launched, and `--resume` resumes in place
        // (docs/sessions/worktree.md *The exit hint names the directory*).
        assert_eq!(
            resume_hint(
                "az",
                "id-1",
                Some("/home/me/.alter-zero/worktrees/1a2b/app")
            ),
            "Resume this session with:\naz -C /home/me/.alter-zero/worktrees/1a2b/app --resume id-1",
        );
        // Quoted for a POSIX shell when a character would split or expand it.
        assert_eq!(
            resume_hint("az", "id-1", Some("/home/me/my app")),
            "Resume this session with:\naz -C '/home/me/my app' --resume id-1",
        );
        assert_eq!(
            resume_hint("az", "id-1", Some("/tmp/it's $HOME")),
            "Resume this session with:\naz -C '/tmp/it'\\''s $HOME' --resume id-1",
        );
    }

    #[test]
    fn no_terminal_error_names_the_cause_and_the_mode_that_needs_none() {
        // The interactive launch with no terminal behind it (cron, CI, a
        // pipe) used to end on main's Debug print of the io::Error. The
        // cause stays verbatim, then the way to run without a terminal, its
        // command alone on the last line like the resume hint's.
        assert_eq!(
            no_terminal_error("az", "No such device or address (os error 6)"),
            "error: could not start the interface: No such device or address (os error 6)\n\
             It needs a terminal; to run without one (cron, CI, a script), use print mode:\n\
             az -p \"your prompt\"",
        );
    }

    #[test]
    fn bin_name_basenames_argv0_and_falls_back() {
        assert_eq!(bin_name(Some("target/debug/alter-zero")), "alter-zero");
        assert_eq!(bin_name(Some("/usr/local/bin/alter-zero")), "alter-zero");
        assert_eq!(bin_name(Some("az")), "az");
        assert_eq!(bin_name(Some("/home/me/.local/bin/az")), "az");
        assert_eq!(bin_name(Some("")), "alter-zero");
        assert_eq!(bin_name(None), "alter-zero");
    }

    #[test]
    fn bin_name_drops_the_executable_suffix_the_command_was_typed_without() {
        // Windows hands the program over as `…\az.exe` (PowerShell passes
        // the resolved path) though `az` was typed; the suffix belongs to the
        // file, so the page and the hints print the command. Windows matches
        // it in any case. Elsewhere the suffix is empty and a file's name is
        // its command, whatever it ends in.
        assert_eq!(strip_exe_suffix("az.exe", ".exe"), "az");
        assert_eq!(strip_exe_suffix("AZ.EXE", ".exe"), "AZ");
        assert_eq!(strip_exe_suffix("alter-zero.exe", ".exe"), "alter-zero");
        assert_eq!(strip_exe_suffix("az", ".exe"), "az");
        // A cut that would split a character is no suffix (and no panic).
        assert_eq!(strip_exe_suffix("ééa", ".exe"), "ééa");
        assert_eq!(strip_exe_suffix("az.exe", ""), "az.exe");
        let exe = format!("/opt/tools/az{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(bin_name(Some(&exe)), "az");
        // A name that was nothing but the suffix names nothing.
        assert_eq!(bin_name(Some(std::env::consts::EXE_SUFFIX)), "alter-zero");
    }

    // ===== the --help page (docs/cli/cli.md) =====

    /// The plain main page — exactly what a pipe receives, and what the
    /// design doc shows.
    const MAIN_PAGE: &str = "\
Alter Zero

Starts an interactive session by default; with -p, answers once and exits.

Usage: alter-zero [OPTIONS] [PROMPT]
       alter-zero -p [OPTIONS] [PROMPT]
       alter-zero mcp <COMMAND>
       alter-zero plugin <COMMAND>
       alter-zero update
       alter-zero herdr install

Commands:
  mcp                            Manage MCP servers in the user config file —
                                 see alter-zero mcp --help
  plugin                         Install and manage plugins and marketplaces —
                                 see alter-zero plugin --help
  update                         Install the newest release over this binary,
                                 if one is out (the checksum-verified installer)
  herdr install                  Add the agent profile to Herdr Desktop

Arguments:
  [PROMPT]                       First message of a new conversation, or the
                                 next of the one --continue/--resume reopens

Options:
  -c, --continue                 Continue the most recent conversation recorded
                                 in this directory
  -r, --resume [ID]              Resume a conversation by the id the exit hint
                                 prints — or pick it from a list, given no ID
  -C, --cwd <DIR>                Run in DIR instead of the current directory
      --permission-mode <MODE>   manual, edit, auto or master, for this run only
      --system-prompt <TEXT>     Use TEXT as the system prompt for this run, in
                                 place of the built-in one
      --system-prompt-file <PATH>
                                 The same, with the prompt read from PATH
      --append-system-prompt <TEXT>
                                 Add TEXT to the system prompt for this run
      --append-system-prompt-file <PATH>
                                 The same, with the text read from PATH
  -h, --help                     Print help
  -V, --version                  Print version

Print mode:
  -p, --print                    Answer PROMPT (or stdin) with no screen: the
                                 answer on stdout, problems on stderr, then exit
      --output-format <FORMAT>   text (the answer), json (one result object) or
                                 stream-json (one event per line)
      --max-turns <N>            Stop after N model replies
      --verbose                  Log each step of the run to stderr";

    /// Strip every `ESC[…m` sequence.
    fn strip_ansi(text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("\x1b[") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let end = after.find('m').expect("a closed SGR sequence");
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn the_plain_main_page_is_the_documented_one() {
        assert_eq!(
            help(HelpPage::Main, HelpStyle::Plain, "alter-zero"),
            MAIN_PAGE
        );
    }

    #[test]
    fn the_main_page_opens_on_the_product_name() {
        // `Alter Zero` — the one constant the app speaks its name from —
        // not the binary's `alter-zero`, which the Usage line names.
        let page = help(HelpPage::Main, HelpStyle::Plain, "alter-zero");
        assert_eq!(page.lines().next(), Some(crate::APP_NAME));
        assert!(page.contains("\nUsage: alter-zero "), "{page}");
    }

    #[test]
    fn main_help_fits_eighty_columns_with_no_trailing_blanks() {
        use unicode_width::UnicodeWidthStr;
        for line in help(HelpPage::Main, HelpStyle::Plain, "alter-zero").lines() {
            assert!(line.width() <= 80, "{line:?}");
            assert_eq!(line.trim_end(), line, "{line:?}");
        }
        // The mcp page's usage forms run past 80 by design; its rows still
        // end on text — the long-cell rule leaves no blank tail anywhere.
        for line in help(HelpPage::Mcp, HelpStyle::Plain, "alter-zero").lines() {
            assert_eq!(line.trim_end(), line, "{line:?}");
        }
    }

    #[test]
    fn a_cell_wider_than_the_column_stands_alone_over_its_description() {
        // clap's rule for a long flag (docs/context/system-prompt.md): the cell on
        // its own line, the description under it at the page's column (33).
        let page = help(HelpPage::Main, HelpStyle::Plain, "alter-zero");
        let column = " ".repeat(33);
        for (cell, description) in [
            (
                "--system-prompt-file <PATH>",
                "The same, with the prompt read from PATH",
            ),
            (
                "--append-system-prompt <TEXT>",
                "Add TEXT to the system prompt for this run",
            ),
            (
                "--append-system-prompt-file <PATH>",
                "The same, with the text read from PATH",
            ),
        ] {
            let want = format!("\n      {cell}\n{column}{description}\n");
            assert!(page.contains(&want), "{cell}:\n{page}");
        }
        // A cell that fits keeps its description beside it.
        assert!(
            page.contains("\n      --system-prompt <TEXT>     Use TEXT"),
            "{page}"
        );
        // And the column did not move for anyone else.
        assert!(
            page.contains("\n  -h, --help                     Print help"),
            "{page}"
        );
        let styled = help(HelpPage::Main, HelpStyle::Ansi, "alter-zero");
        assert!(
            styled.contains("\x1b[1m    --append-system-prompt-file\x1b[0m <PATH>\n"),
            "{styled}"
        );
    }

    #[test]
    fn ansi_help_strips_back_to_the_plain_page() {
        for page in [HelpPage::Main, HelpPage::Mcp] {
            let styled = help(page, HelpStyle::Ansi, "alter-zero");
            let plain = help(page, HelpStyle::Plain, "alter-zero");
            assert_ne!(styled, plain, "{page:?} is dressed");
            assert_eq!(strip_ansi(&styled), plain, "{page:?}");
        }
    }

    #[test]
    fn ansi_help_dresses_the_title_headings_and_literals() {
        let styled = help(HelpPage::Main, HelpStyle::Ansi, "alter-zero");
        let heading = |text: &str| format!("\x1b[1;36m{text}\x1b[0m");
        // The title wears the heading style — the same colour as Usage /
        // Commands / Options.
        assert!(styled.starts_with(&heading("Alter Zero")), "{styled}");
        for h in ["Usage:", "Commands:", "Arguments:", "Options:"] {
            assert!(
                styled.contains(&heading(h)),
                "{h} styled as a heading:\n{styled}"
            );
        }
        // Literals are bold; placeholders wear nothing.
        assert!(
            styled.contains("\x1b[1malter-zero\x1b[0m [OPTIONS] [PROMPT]"),
            "{styled}"
        );
        assert!(
            styled.contains("\x1b[1malter-zero mcp\x1b[0m <COMMAND>"),
            "{styled}"
        );
        assert!(
            styled.contains("\x1b[1m-r, --resume\x1b[0m [ID]              Resume"),
            "{styled}"
        );
        assert!(
            styled.contains("\n  [PROMPT]                       First"),
            "{styled}"
        );
        // The headless section is a section like any other, and a long-only
        // flag's pad rides inside its literal.
        assert!(styled.contains("\x1b[1;36mPrint mode:\x1b[0m"), "{styled}");
        assert!(
            styled.contains("\x1b[1malter-zero -p\x1b[0m [OPTIONS] [PROMPT]"),
            "{styled}"
        );
        assert!(
            styled.contains("\x1b[1m    --max-turns\x1b[0m <N>"),
            "{styled}"
        );
        assert!(!styled.contains("\x1b[1m[PROMPT]"), "{styled}");
        // An empty literal never emits an empty escape pair.
        assert!(!styled.contains("\x1b[1m\x1b[0m"), "{styled}");
    }

    #[test]
    fn the_mcp_page_is_titled_by_its_command_over_the_six_usage_lines() {
        let page = help(HelpPage::Mcp, HelpStyle::Plain, "alter-zero");
        assert_eq!(page.lines().next(), Some("alter-zero mcp"));
        assert!(
            page.contains("\nUsage: alter-zero mcp add <name> --url <URL> [--transport http|sse]"),
            "{page}"
        );
        assert_eq!(
            page.matches("\n       alter-zero mcp ").count(),
            5,
            "{page}"
        );
        assert!(page.contains("\n       alter-zero mcp list\n"), "{page}");
        // The options column is the widest cell plus the gap.
        assert!(
            page.contains("\nOptions:\n  -t, --transport <T>   Pin the transport"),
            "{page}"
        );
        assert!(
            page.contains("\n  -e, --env KEY=VALUE   Environment"),
            "{page}"
        );
        assert!(page.contains("ALTER_ZERO_MCP_FILE"), "{page}");
        let styled = help(HelpPage::Mcp, HelpStyle::Ansi, "alter-zero");
        assert!(
            styled.starts_with("\x1b[1;36malter-zero mcp\x1b[0m\n"),
            "{styled}"
        );
        assert!(
            styled.contains("\x1b[1malter-zero mcp add-json\x1b[0m <name>"),
            "{styled}"
        );
    }

    #[test]
    fn a_usage_error_is_the_error_line_the_usage_block_and_the_help_pointer() {
        let text = usage_error(
            HelpPage::Main,
            "unrecognized argument: --frob",
            HelpStyle::Plain,
            "alter-zero",
        );
        assert_eq!(
            text,
            "error: unrecognized argument: --frob\n\n\
             Usage: alter-zero [OPTIONS] [PROMPT]\n       alter-zero -p [OPTIONS] [PROMPT]\n       \
             alter-zero mcp <COMMAND>\n       alter-zero plugin <COMMAND>\n       \
             alter-zero update\n       alter-zero herdr install\n\n\
             For more information, try '--help'."
        );
        let styled = usage_error(HelpPage::Main, "x", HelpStyle::Ansi, "alter-zero");
        assert!(
            styled.starts_with("\x1b[1;31merror:\x1b[0m x\n"),
            "{styled}"
        );
        assert_eq!(
            strip_ansi(&styled),
            usage_error(HelpPage::Main, "x", HelpStyle::Plain, "alter-zero")
        );
        let mcp = usage_error(
            HelpPage::Mcp,
            "mcp add needs a server name",
            HelpStyle::Plain,
            "alter-zero",
        );
        assert!(
            mcp.starts_with("error: mcp add needs a server name\n\nUsage: alter-zero mcp add "),
            "{mcp}"
        );
        assert!(
            mcp.ends_with("       alter-zero mcp list\n\nFor more information, try '--help'."),
            "{mcp}"
        );
    }

    #[test]
    fn the_pages_name_the_program_as_it_was_run() {
        // `az --help` reads `Usage: az …`: the page names the command the
        // user typed (a short link, a renamed copy), never one the install
        // may not have — `alter-zero` is only what a run as `alter-zero`
        // prints (docs/cli/cli.md *The program's name*).
        assert_eq!(
            help(HelpPage::Main, HelpStyle::Plain, "az"),
            MAIN_PAGE.replace("alter-zero", "az")
        );
        let styled = help(HelpPage::Main, HelpStyle::Ansi, "az");
        assert!(
            styled.contains("\x1b[1maz\x1b[0m [OPTIONS] [PROMPT]"),
            "{styled}"
        );
        assert!(
            styled.contains("\x1b[1maz mcp\x1b[0m <COMMAND>"),
            "{styled}"
        );
        assert_eq!(
            strip_ansi(&styled),
            help(HelpPage::Main, HelpStyle::Plain, "az")
        );

        let mcp = help(HelpPage::Mcp, HelpStyle::Plain, "az");
        assert!(mcp.starts_with("az mcp\n"), "{mcp}");
        assert!(
            mcp.contains("\nUsage: az mcp add <name> --url <URL> [--transport http|sse]"),
            "{mcp}"
        );
        assert_eq!(mcp.matches("\n       az mcp ").count(), 5, "{mcp}");
        assert!(!mcp.contains("alter-zero mcp"), "{mcp}");
        // The config file's path is a path, not the command: it keeps its
        // directory's name whatever the program is called.
        assert!(mcp.contains("~/.alter-zero/mcp.json"), "{mcp}");

        let plugin = help(HelpPage::Plugin, HelpStyle::Plain, "az");
        assert!(plugin.starts_with("az plugin\n"), "{plugin}");
        assert!(
            plugin.contains("\nUsage: az plugin install <plugin>[@<marketplace>]\n"),
            "{plugin}"
        );
        assert!(!plugin.contains("alter-zero"), "{plugin}");

        // Every token is replaced, and none sits in a row's cell, whose
        // width sets the page's columns (PROGRAM).
        for page in [HelpPage::Main, HelpPage::Mcp, HelpPage::Plugin] {
            for style in [HelpStyle::Plain, HelpStyle::Ansi] {
                let text = help(page, style, "az");
                assert!(!text.contains(PROGRAM), "{text}");
            }
            for row in page.doc().sections.iter().flat_map(|s| s.rows) {
                assert!(!row.literal.contains(PROGRAM), "{}", row.literal);
                assert!(!row.placeholder.contains(PROGRAM), "{}", row.placeholder);
            }
        }
    }

    #[test]
    fn a_usage_error_names_the_program_and_leaves_the_message_as_given() {
        assert_eq!(
            usage_error(
                HelpPage::Main,
                "unrecognized argument: --frob",
                HelpStyle::Plain,
                "az"
            ),
            usage_error(
                HelpPage::Main,
                "unrecognized argument: --frob",
                HelpStyle::Plain,
                "alter-zero"
            )
            .replace("alter-zero", "az")
        );
        let mcp = usage_error(
            HelpPage::Mcp,
            "mcp add needs a server name",
            HelpStyle::Plain,
            "az",
        );
        assert!(
            mcp.starts_with("error: mcp add needs a server name\n\nUsage: az mcp add "),
            "{mcp}"
        );
        // The message carries what the user typed; an argument that reads
        // like the page's name token comes back exactly as typed.
        let typed = format!("unrecognized argument: --{PROGRAM}");
        let text = usage_error(HelpPage::Main, &typed, HelpStyle::Plain, "az");
        assert!(text.starts_with(&format!("error: {typed}\n")), "{text}");
    }

    #[test]
    fn colour_is_on_unless_no_color_is_set_or_the_terminal_is_dumb() {
        assert!(colour_enabled(None, Some("xterm-256color")));
        assert!(colour_enabled(None, None));
        // https://no-color.org: only a NON-empty NO_COLOR disables.
        assert!(colour_enabled(Some(""), Some("xterm")));
        assert!(!colour_enabled(Some("1"), Some("xterm")));
        assert!(!colour_enabled(None, Some("dumb")));
    }

    // ===== the update subcommand (docs/distribution/update.md) =====

    #[test]
    fn update_routes_as_the_first_argument_only_and_takes_nothing() {
        assert_eq!(parsed(&["update"]), Ok(Cli::Update));
        let err = parsed(&["update", "now"]).unwrap_err();
        assert!(err.contains("update takes no arguments"), "{err}");
        let err = parsed(&["update", "--help"]).unwrap_err();
        assert!(err.contains("update takes no arguments"), "{err}");
        // Anywhere else the word is a prompt like any other.
        assert!(matches!(
            parsed(&["-c", "update"]),
            Ok(Cli::Session(SessionArgs { prompt: Some(p), .. })) if p == "update"
        ));
    }

    // ===== Herdr Desktop (docs/cli/herdr.md) =====

    #[test]
    fn only_an_explicit_herdr_install_can_write_a_profile() {
        assert_eq!(parsed(&["herdr", "install"]), Ok(Cli::HerdrInstall));
        assert_eq!(parsed(&["herdr", "--help"]), Ok(Cli::Help));
        for args in [&["herdr", "other"][..], &["herdr", "install", "extra"]] {
            assert!(parsed(args).is_err(), "{args:?}");
        }
        assert!(matches!(
            parsed(&["--", "herdr"]),
            Ok(Cli::Session(SessionArgs { prompt: Some(p), .. })) if p == "herdr"
        ));
    }

    // ===== the plugin subcommand (docs/extensions/plugins.md *From a shell*) =====

    /// `parse` expecting the `plugin` route.
    fn parsed_plugin(args: &[&str]) -> Result<PluginCli, String> {
        let mut all = vec!["plugin"];
        all.extend_from_slice(args);
        match parsed(&all) {
            Ok(Cli::Plugin(cmd)) => Ok(cmd),
            Ok(other) => panic!("expected a plugin command, got {other:?}"),
            Err(err) => Err(err),
        }
    }

    #[test]
    fn plugin_routes_as_the_first_argument_only() {
        assert_eq!(
            parsed_plugin(&["list"]),
            Ok(PluginCli::List { available: false })
        );
        // Anywhere else the word is a prompt like any other.
        assert!(matches!(
            parsed(&["-c", "plugin"]),
            Ok(Cli::Session(SessionArgs { prompt: Some(p), .. })) if p == "plugin"
        ));
    }

    #[test]
    fn plugin_commands_take_a_plugin_and_both_references_spellings() {
        let plugin = |name: &str| name.to_string();
        assert_eq!(
            parsed_plugin(&["install", "hookify@official"]),
            Ok(PluginCli::Install {
                plugin: plugin("hookify@official")
            })
        );
        // Claude Code's `add`/`remove`, codex's `rm`, and `upgrade`.
        assert_eq!(
            parsed_plugin(&["add", "hookify"]),
            Ok(PluginCli::Install {
                plugin: plugin("hookify")
            })
        );
        for verb in ["uninstall", "remove", "rm"] {
            assert_eq!(
                parsed_plugin(&[verb, "hookify"]),
                Ok(PluginCli::Uninstall {
                    plugin: plugin("hookify")
                }),
                "{verb}"
            );
        }
        for verb in ["update", "upgrade"] {
            assert_eq!(
                parsed_plugin(&[verb]),
                Ok(PluginCli::Update { plugin: None }),
                "{verb}"
            );
            assert_eq!(
                parsed_plugin(&[verb, "lint"]),
                Ok(PluginCli::Update {
                    plugin: Some(plugin("lint"))
                }),
                "{verb}"
            );
        }
        assert_eq!(
            parsed_plugin(&["enable", "lint"]),
            Ok(PluginCli::Enable {
                plugin: plugin("lint")
            })
        );
        assert_eq!(
            parsed_plugin(&["disable", "lint"]),
            Ok(PluginCli::Disable {
                plugin: plugin("lint")
            })
        );
        assert_eq!(
            parsed_plugin(&["list", "--available"]),
            Ok(PluginCli::List { available: true })
        );
    }

    #[test]
    fn plugin_marketplace_commands_take_a_source_or_a_name() {
        assert_eq!(
            parsed_plugin(&["marketplace", "add", "anthropics/claude-plugins-official"]),
            Ok(PluginCli::MarketplaceAdd {
                source: "anthropics/claude-plugins-official".to_string()
            })
        );
        assert_eq!(
            parsed_plugin(&["marketplace", "list"]),
            Ok(PluginCli::MarketplaceList)
        );
        assert_eq!(
            parsed_plugin(&["marketplace", "update"]),
            Ok(PluginCli::MarketplaceUpdate { name: None })
        );
        assert_eq!(
            parsed_plugin(&["marketplace", "update", "team"]),
            Ok(PluginCli::MarketplaceUpdate {
                name: Some("team".to_string())
            })
        );
        for verb in ["remove", "rm"] {
            assert_eq!(
                parsed_plugin(&["marketplace", verb, "team"]),
                Ok(PluginCli::MarketplaceRemove {
                    name: "team".to_string()
                }),
                "{verb}"
            );
        }
    }

    #[test]
    fn plugin_grammar_errors_say_what_was_expected() {
        let err = parsed_plugin(&[]).unwrap_err();
        assert!(err.contains("install"), "{err}");
        let err = parsed_plugin(&["install"]).unwrap_err();
        assert!(err.contains("needs a plugin"), "{err}");
        let err = parsed_plugin(&["install", "a", "b"]).unwrap_err();
        assert!(err.contains("unrecognized argument: b"), "{err}");
        let err = parsed_plugin(&["list", "--all"]).unwrap_err();
        assert!(err.contains("--all"), "{err}");
        let err = parsed_plugin(&["frobnicate"]).unwrap_err();
        assert!(err.contains("frobnicate"), "{err}");
        let err = parsed_plugin(&["marketplace"]).unwrap_err();
        assert!(err.contains("add, list, update or remove"), "{err}");
        let err = parsed_plugin(&["marketplace", "add"]).unwrap_err();
        assert!(err.contains("needs a source"), "{err}");
        let err = parsed_plugin(&["marketplace", "remove"]).unwrap_err();
        assert!(err.contains("needs a marketplace name"), "{err}");
    }

    #[test]
    fn plugin_help_is_asked_for_anywhere() {
        for args in [
            &["--help"][..],
            &["-h"],
            &["install", "--help"],
            &["marketplace", "-h"],
            &["marketplace", "add", "--help"],
        ] {
            assert_eq!(parsed_plugin(args), Ok(PluginCli::Help), "{args:?}");
        }
    }

    #[test]
    fn the_plugin_page_lists_every_command_in_eighty_columns() {
        use unicode_width::UnicodeWidthStr;
        let page = help(HelpPage::Plugin, HelpStyle::Plain, "alter-zero");
        assert!(page.starts_with("alter-zero plugin\n"), "{page}");
        for form in [
            "alter-zero plugin install <plugin>[@<marketplace>]",
            "alter-zero plugin marketplace add <source>",
            "alter-zero plugin list [--available]",
        ] {
            assert!(page.contains(form), "{form}:\n{page}");
        }
        for line in page.lines() {
            assert!(line.width() <= 80, "{line:?}");
            assert_eq!(line.trim_end(), line, "{line:?}");
        }
        let styled = help(HelpPage::Plugin, HelpStyle::Ansi, "alter-zero");
        assert_eq!(strip_ansi(&styled), page);
    }

    // ===== the mcp subcommand (docs/cli/mcp-cli.md) =====

    use crate::mcp::McpServerConfig;
    use std::collections::BTreeMap;

    /// `parse` expecting the `mcp` route.
    fn parsed_mcp(args: &[&str]) -> Result<McpCli, String> {
        match parsed(args) {
            Ok(Cli::Mcp(cmd)) => Ok(cmd),
            Ok(other) => panic!("expected an mcp command, got {other:?}"),
            Err(err) => Err(err),
        }
    }

    /// `mcp add` takes a pre-registered OAuth client the way other MCP
    /// clients' CLIs do — `--client-id`, `--callback-port`, and
    /// `--client-secret` as a switch, since a secret on the command line
    /// lands in the shell history and the process list (`docs/cli/mcp-cli.md`).
    #[test]
    fn mcp_add_takes_a_preregistered_oauth_client() {
        let Ok(McpCli::Add {
            name,
            config,
            client_secret,
        }) = parsed_mcp(&[
            "mcp",
            "add",
            "calendar",
            "--url",
            "https://calendarmcp.googleapis.com/mcp/v1",
            "--client-id",
            "123.apps.googleusercontent.com",
            "--callback-port",
            "8976",
            "--client-secret",
        ])
        else {
            panic!("an add");
        };
        assert_eq!(name, "calendar");
        assert!(client_secret);
        let oauth = config.oauth().expect("the client");
        assert_eq!(
            oauth.client_id.as_deref(),
            Some("123.apps.googleusercontent.com")
        );
        assert_eq!(oauth.callback_port, Some(8976));
        assert_eq!(oauth.client_secret, None, "never written to the file");
        for (args, needle) in [
            (
                &[
                    "mcp",
                    "add",
                    "x",
                    "--url",
                    "https://x/mcp",
                    "--client-secret=s",
                ][..],
                "never",
            ),
            (
                &[
                    "mcp",
                    "add",
                    "x",
                    "--url",
                    "https://x/mcp",
                    "--callback-port",
                    "0",
                ],
                "--callback-port",
            ),
            (
                &[
                    "mcp",
                    "add",
                    "x",
                    "--url",
                    "https://x/mcp",
                    "--client-secret",
                ],
                "--client-id",
            ),
            (
                &["mcp", "add", "x", "--client-id", "c", "--", "srv"],
                "remote",
            ),
        ] {
            let error = parsed_mcp(args).expect_err("refused");
            assert!(error.contains(needle), "{args:?}: {error}");
        }
        // `add-json` names its client in the entry, and takes the switch.
        let Ok(McpCli::Add { client_secret, .. }) = parsed_mcp(&[
            "mcp",
            "add-json",
            "cal",
            r#"{"url":"https://x/mcp","oauth":{"clientId":"c"}}"#,
            "--client-secret",
        ]) else {
            panic!("an add");
        };
        assert!(client_secret);
        let error = parsed_mcp(&[
            "mcp",
            "add-json",
            "cal",
            r#"{"url":"https://x/mcp"}"#,
            "--client-secret",
        ])
        .expect_err("no client to keep a secret for");
        assert!(error.contains("clientId"), "{error}");
    }

    fn pairs(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn mcp_add_with_a_bare_url_is_http_with_the_sse_fallback() {
        // The default remote add writes the type-less `{"url": …}` shape —
        // try streamable HTTP, retry as legacy SSE (docs/extensions/mcp.md).
        let want = Ok(McpCli::Add {
            name: "vercel".to_string(),
            config: McpServerConfig::Http {
                url: "https://mcp.vercel.com".to_string(),
                headers: BTreeMap::new(),
                sse_fallback: true,
                oauth: None,
            },
            client_secret: false,
        });
        assert_eq!(
            parsed_mcp(&["mcp", "add", "vercel", "--url", "https://mcp.vercel.com"]),
            want
        );
        // Attached value and flags-before-name both parse.
        assert_eq!(
            parsed_mcp(&["mcp", "add", "vercel", "--url=https://mcp.vercel.com"]),
            want
        );
        assert_eq!(
            parsed_mcp(&["mcp", "add", "--url", "https://mcp.vercel.com", "vercel"]),
            want
        );
    }

    #[test]
    fn mcp_add_transport_pins_the_remote_kind() {
        let http = parsed_mcp(&[
            "mcp",
            "add",
            "vercel",
            "--transport",
            "http",
            "--url",
            "https://x",
        ]);
        assert_eq!(
            http,
            Ok(McpCli::Add {
                name: "vercel".to_string(),
                config: McpServerConfig::Http {
                    url: "https://x".to_string(),
                    headers: BTreeMap::new(),
                    sse_fallback: false,
                    oauth: None,
                },
                client_secret: false,
            })
        );
        let sse = parsed_mcp(&["mcp", "add", "old", "-t", "sse", "--url", "https://x/sse"]);
        assert_eq!(
            sse,
            Ok(McpCli::Add {
                name: "old".to_string(),
                config: McpServerConfig::Sse {
                    url: "https://x/sse".to_string(),
                    headers: BTreeMap::new(),
                    oauth: None,
                },
                client_secret: false,
            })
        );
        // `--transport stdio` is the explicit spelling of the command form.
        let stdio = parsed_mcp(&["mcp", "add", "docs", "--transport", "stdio", "--", "server"]);
        assert_eq!(
            stdio,
            Ok(McpCli::Add {
                name: "docs".to_string(),
                config: McpServerConfig::Stdio {
                    command: "server".to_string(),
                    args: Vec::new(),
                    env: BTreeMap::new(),
                    cwd: None,
                },
                client_secret: false,
            })
        );
        let err = parsed_mcp(&["mcp", "add", "x", "-t", "ws", "--url", "https://x"])
            .expect_err("bad transport");
        assert!(
            err.contains("ws") && err.contains("stdio, http or sse"),
            "{err}"
        );
    }

    #[test]
    fn mcp_add_captures_the_command_raw_from_its_first_token() {
        // The child's own flags survive with no `--` needed (codex's
        // trailing capture; Claude Code errors with `unknown option` here).
        let got = parsed_mcp(&["mcp", "add", "docs", "npx", "-y", "pkg", "--port", "4000"]);
        assert_eq!(
            got,
            Ok(McpCli::Add {
                name: "docs".to_string(),
                config: McpServerConfig::Stdio {
                    command: "npx".to_string(),
                    args: ["-y", "pkg", "--port", "4000"]
                        .iter()
                        .map(ToString::to_string)
                        .collect(),
                    env: BTreeMap::new(),
                    cwd: None,
                },
                client_secret: false,
            })
        );
        // `--` starts the command outright — needed when its first word
        // leads with a dash, and `--help` after it belongs to the child.
        let dashed = parsed_mcp(&["mcp", "add", "x", "--", "-weird", "--help"]);
        assert_eq!(
            dashed,
            Ok(McpCli::Add {
                name: "x".to_string(),
                config: McpServerConfig::Stdio {
                    command: "-weird".to_string(),
                    args: vec!["--help".to_string()],
                    env: BTreeMap::new(),
                    cwd: None,
                },
                client_secret: false,
            })
        );
    }

    #[test]
    fn mcp_add_env_and_headers_parse_and_repeat() {
        let got = parsed_mcp(&[
            "mcp", "add", "srv", "-e", "A=1", "--env", "B=x=y", "--env", "C=", "--", "cmd",
        ]);
        assert_eq!(
            got,
            Ok(McpCli::Add {
                name: "srv".to_string(),
                config: McpServerConfig::Stdio {
                    command: "cmd".to_string(),
                    args: Vec::new(),
                    // First `=` splits; empty values are legal.
                    env: pairs(&[("A", "1"), ("B", "x=y"), ("C", "")]),
                    cwd: None,
                },
                client_secret: false,
            })
        );
        let got = parsed_mcp(&[
            "mcp",
            "add",
            "api",
            "--url",
            "https://x",
            "-H",
            "Authorization: Bearer a:b",
            "--header",
            " X-Custom :v ",
        ]);
        assert_eq!(
            got,
            Ok(McpCli::Add {
                name: "api".to_string(),
                config: McpServerConfig::Http {
                    url: "https://x".to_string(),
                    // First `:` splits, both sides trimmed.
                    headers: pairs(&[("Authorization", "Bearer a:b"), ("X-Custom", "v")]),
                    sse_fallback: true,
                    oauth: None,
                },
                client_secret: false,
            })
        );
        let err = parsed_mcp(&["mcp", "add", "x", "-e", "NOEQ", "--", "c"]).expect_err("bad env");
        assert!(err.contains("NOEQ") && err.contains("KEY=VALUE"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "x", "--url", "u", "-H", "nocolon"])
            .expect_err("bad header");
        assert!(
            err.contains("nocolon") && err.contains("Name: Value"),
            "{err}"
        );
        let err =
            parsed_mcp(&["mcp", "add", "x", "--url", "u", "-H", ": v"]).expect_err("empty name");
        assert!(err.contains(": v"), "{err}");
    }

    #[test]
    fn mcp_add_rejects_conflicting_forms() {
        let err =
            parsed_mcp(&["mcp", "add", "x", "--url", "https://u", "--", "cmd"]).expect_err("both");
        assert!(err.contains("not both"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "x"]).expect_err("neither");
        assert!(err.contains("--url") && err.contains("command"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "x", "--url", "u", "-e", "A=1"]).expect_err("env+url");
        assert!(err.contains("--env") && err.contains("stdio"), "{err}");
        let err =
            parsed_mcp(&["mcp", "add", "x", "-H", "A: b", "--", "cmd"]).expect_err("header+cmd");
        assert!(err.contains("--header") && err.contains("remote"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "x", "-t", "stdio", "--url", "u"])
            .expect_err("stdio with url");
        assert!(err.contains("--transport stdio"), "{err}");
        let err =
            parsed_mcp(&["mcp", "add", "x", "-t", "http", "--", "cmd"]).expect_err("http with cmd");
        assert!(err.contains("--transport http"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "--url", "u"]).expect_err("no name");
        assert!(err.contains("server name"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "my server", "--url", "u"]).expect_err("bad name");
        assert!(err.contains("my server"), "{err}");
        let err = parsed_mcp(&["mcp", "add", "x", "--frob", "--url", "u"]).expect_err("bad flag");
        assert!(err.contains("--frob"), "{err}");
    }

    #[test]
    fn mcp_add_json_routes_through_the_one_entry_schema() {
        let got = parsed_mcp(&[
            "mcp",
            "add-json",
            "wiki",
            r#"{"type": "http", "url": "https://x/mcp"}"#,
        ]);
        assert_eq!(
            got,
            Ok(McpCli::Add {
                name: "wiki".to_string(),
                config: McpServerConfig::Http {
                    url: "https://x/mcp".to_string(),
                    headers: BTreeMap::new(),
                    sse_fallback: false,
                    oauth: None,
                },
                client_secret: false,
            })
        );
        let err = parsed_mcp(&["mcp", "add-json", "wiki", "{not json"]).expect_err("bad json");
        assert!(err.contains("not valid JSON"), "{err}");
        let err = parsed_mcp(&["mcp", "add-json", "wiki"]).expect_err("missing json");
        assert!(err.contains("JSON"), "{err}");
    }

    #[test]
    fn mcp_remove_get_and_list_parse() {
        assert_eq!(
            parsed_mcp(&["mcp", "remove", "wiki"]),
            Ok(McpCli::Remove {
                name: "wiki".to_string()
            })
        );
        assert_eq!(
            parsed_mcp(&["mcp", "get", "wiki"]),
            Ok(McpCli::Get {
                name: "wiki".to_string()
            })
        );
        assert_eq!(parsed_mcp(&["mcp", "list"]), Ok(McpCli::List));
        let err = parsed_mcp(&["mcp", "remove"]).expect_err("missing name");
        assert!(err.contains("server name"), "{err}");
        let err = parsed_mcp(&["mcp", "list", "extra"]).expect_err("stray");
        assert!(err.contains("extra"), "{err}");
        let err = parsed_mcp(&["mcp", "get", "a", "b"]).expect_err("stray");
        assert!(err.contains("b"), "{err}");
    }

    #[test]
    fn mcp_help_and_subcommand_errors() {
        assert_eq!(parsed_mcp(&["mcp", "--help"]), Ok(McpCli::Help));
        assert_eq!(parsed_mcp(&["mcp", "-h"]), Ok(McpCli::Help));
        assert_eq!(parsed_mcp(&["mcp", "add", "--help"]), Ok(McpCli::Help));
        assert_eq!(parsed_mcp(&["mcp", "list", "-h"]), Ok(McpCli::Help));
        let err = parsed_mcp(&["mcp"]).expect_err("bare mcp");
        assert!(err.contains("add") && err.contains("list"), "{err}");
        let err = parsed_mcp(&["mcp", "frobnicate"]).expect_err("unknown sub");
        assert!(err.contains("frobnicate"), "{err}");
    }

    #[test]
    fn mcp_is_a_first_argument_only() {
        // Anywhere else it is a word of the prompt like any other.
        assert_eq!(
            parsed(&["--continue", "mcp"]),
            session(SessionStart::Continue, Some("mcp"))
        );
    }
}
