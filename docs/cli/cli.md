# CLI — `--help`, the `[PROMPT]` shortcut, `--continue`, `--resume [id]`, and the exit hint

Claude Code's session CLI, ported onto the `/resume` rollout files
(`docs/sessions/resume.md`): `alter-zero --continue` reopens the newest conversation
recorded in the current directory, `alter-zero --resume {id}` reopens a
specific session from anywhere, a bare `alter-zero --resume` opens the
`/resume` picker as the very first screen — and quitting a session that
recorded anything prints the copy-paste command that brings it back. On top
of those, **a quoted message is a `[PROMPT]`** — `alter-zero "fix the
failing test"` boots straight into that turn, and `alter-zero --resume {id}
"and now the docs"` sends it into the reopened conversation — and `--help`
is a titled, sectioned page in the app's own colour. (The same pre-TUI
boundary also answers the `mcp` subcommand family — `alter-zero mcp
add/add-json/remove/get/list`, `docs/cli/mcp-cli.md` — and `alter-zero
update`, which installs the newest release over this binary through the
one-line installer, `docs/distribution/update.md`; each is routed by its first argument
before the flag grammar below applies.) **`-p` runs the same session with no
screen** — one prompt in, the answer on stdout, an exit status out — with
its own section on the page; the run itself is `docs/cli/headless.md`, and this
page covers only its grammar. Either kind of run can also set its system
prompt (`--system-prompt`, `--append-system-prompt` and their `-file`
forms, `docs/context/system-prompt.md`).

```
$ alter-zero --help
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
      --verbose                  Log each step of the run to stderr
```

```
────────────────────────────────────────────────────────────────────────────
❯
────────────────────────────────────────────────────────────────────────────
  ◆ dummy_model_name
  ▸ ~/repo ⎇ main                                                    ⏵⏵ auto

Resume this session with:
alter-zero --resume 18a9f2c33d41e5b6-1a2b
```

## What Claude Code does (findings)

- `claude --continue` / `-c` — non-interactive: load the most recent
  conversation **in the current directory** and carry on. With nothing to
  continue it errors out ("No conversation found to continue") instead of
  starting fresh, so a scripted `-c` can't silently lose its thread.
- `claude --resume [id]` / `-r` — with an id (Claude's are UUIDs), resume
  that session; **bare**, open the interactive session picker. An unknown id
  is an error, not a fresh session.
- `claude "prompt"` — one optional positional, *the* prompt: the session
  boots and that message is its first turn. `claude -c "prompt"` and
  `claude -r {id} "prompt"` send it into the reopened conversation. A
  second positional is `error: too many arguments`, never joined; and
  `--resume` takes the next token as its id greedily, so `claude --resume
  "prompt"` looks that "id" up and fails.
- `claude --help` — commander's page: a `Usage:` line, a one-line
  description, then `Arguments:` / `Options:` / `Commands:` sections with
  the descriptions aligned in one column.
- Both session flags are startup-only concerns; in-session behaviour is
  unchanged.

## What we build

The same surfaces, sized to this codebase: a pure `cli` module (the arg
grammar, the help *pages* and the hint/usage strings), two pure `session`
helpers (the filename → id mapping and the newest-in-cwd pick), and a thin
boundary in `src/tui/startup.rs` that resolves flags to a rollout *path* —
and the prompt to a first turn — before the terminal is ever touched.

### Session ids

The id is the one the recorder already mints (`docs/sessions/resume.md`): the
`{id}` segment of `rollout-YYYY-MM-DDThh-mm-ss-{id}.jsonl`, also recorded on
the file's `session_meta` line — nanos-since-epoch + pid in hex. Nothing
about the on-disk format changes; the id merely becomes *addressable*:

- `session::rollout_file_id(file_name)` extracts it back out of a rollout
  filename (`None` for foreign names — the stamp's shape is checked, so a
  stray `rollout-notes.jsonl` can't yield a garbage id).
- `--resume {arg}` matches, in order: an existing rollout **path** (handy —
  the sessions dir is plain files), an exact **filename**, an exact **id**,
  then a **unique id prefix** (two matches make the prefix ambiguous — an
  error listing nothing, never a guess). The scan reuses the `/resume`
  listing's newest-first date-dir walk and needs no head reads.

### The `[PROMPT]` shortcut

`alter-zero "…"` is Enter without the composer: the message is recorded
into the ↑ input history (it *was* submitted), committed as the `❯`
bubble under the banner, and the turn spawns on it — the boundary's
`Session::submit_startup_prompt` (`src/tui/turn.rs`, beside every other
way a turn begins) runs `App::input_history.record` and then the same
`start_turn` the `Submit` key arm calls, so the CLI path can never drift
from the typed one. It runs **after** the session directive is applied and
the first frame is scheduled, so with `--continue`/`--resume {id}` the
loaded transcript sits above the new bubble and the turn appends to the
adopted rollout file; on a fresh launch the banner, the bubble and the
streaming strip land in the first synchronized frame together, exactly as
a fast Enter would paint them.

The grammar (`cli::parse`):

- **One positional, anywhere among the flags.** `alter-zero "p" -c` and
  `alter-zero -c "p"` are the same invocation. A second positional is a
  usage error naming it — `unexpected argument: bug (quote the prompt so
  the shell passes it as one argument)` — rather than a join: `alter-zero
  write a -c program` would otherwise read `-c` as `--continue`, and a
  prompt that silently loses a word is worse than one that has to be
  quoted. Claude Code errors here too.
- **`--` ends the flags**; what follows must be exactly that one prompt, so
  a message that starts with a dash is reachable (`alter-zero --
  "-flags first, then prose"`).
- **A blank prompt is a usage error** (`the prompt is empty`): an empty
  string is what a shell hands over when a variable was unset, and Enter
  refuses a blank draft too.
- **The prompt is a message, verbatim.** A leading `!` or `/` is sent to
  the model as text, not run as a shell command or a slash command — the
  composer's `!`/`/` grammars are keystroke grammars, and a script has
  `alter-zero mcp …` for the one thing it might have wanted `/mcp` for.
- **`--resume` keeps taking the next non-dash argument as its id**, so
  `alter-zero --resume "fix the bug"` resolves `fix the bug` as an id and
  fails with `No session found for id: fix the bug` (Claude Code's
  behaviour; the lookup's hint names the picker). To send a prompt into a
  reopened session, name the session: `--resume {id} "prompt"`, or
  `--continue "prompt"` for the newest one here.
- **A prompt with the bare picker is refused** — `alter-zero "p" --resume`
  is `--resume needs a session id to send a prompt into (or use
  --continue)`. The picker is interactive and dismissable, and a prompt
  parked behind it would either start a fresh conversation on Esc or have
  to be dropped: two surprising outcomes for one flag, so the grammar
  says no up front.

### The `--help` page

One renderer, three pages: `cli::help(page, style, bin)` renders
`HelpPage::Main`, `HelpPage::Mcp` or `HelpPage::Plugin` from its `HelpDoc` —
a title, a description, the `Usage:` lines, and the sections' rows — the
way clap and cargo do, so a reader who knows any Rust CLI knows where to
look. `bin` is the command as it was run (*The program's name*, below):



- **The title is `Alter Zero`** — `crate::APP_NAME`, the one place the
  app's name lives — on the first line, wearing the *heading* style: the
  page names the product, and the command below it (`az`, `alter-zero`)
  names the binary. The `mcp` page is titled by its command, `az mcp`, in
  the same style.
- **The description** is the line under it, and it describes the
  *invocation*, not the product: `Starts an interactive session by
  default; with -p, answers once and exits.` Both references write this
  line the same way — codex's *"If no subcommand is specified, options
  will be forwarded to the interactive CLI"*, Claude Code's *"starts an
  interactive session by default, use -p/--print for non-interactive
  output"* — because a help page is opened to find out how to run
  something, not to be sold it; what the app *is* belongs to the README.
  One line, since it is the first thing read and a paragraph there is a
  paragraph skipped, and under 80 columns like everything else
  (`main_help_fits_eighty_columns` pins it).
- **`Usage:`** is inline, the way clap prints it — `Usage: az
  [OPTIONS] [PROMPT]` — with each further form on its own line indented to
  the first (seven spaces). The command words (`az`, `mcp`) are
  *literals*; the bracketed and angled parts are *placeholders*.
- **Sections** — `Commands:`, `Arguments:`, `Options:` — each a heading
  over rows of `  {literal}{placeholder}   {description}`: two columns of
  indent, the widest literal cell in the section table, three more
  columns, then the description; a multi-line description continues at
  that same column. Nothing wraps at render time — every description is
  pre-wrapped in the source, so the page reads on disk exactly as it
  prints and a test can pin it.
- **A long cell does not widen the column.** A cell wider than
  `HELP_CELL_MAX` (28 columns) is left out of the column's width and its
  description starts on the next line, at that column — clap's rule for a
  long flag. The system prompt flags are why (`--append-system-prompt-file
  <PATH>`): fitted to them, the page's one description column would leave
  37 columns for every description (`docs/context/system-prompt.md`).
- **Styles.** `HelpStyle::Plain` emits no escapes at all — the string the
  tests compare against and what a pipe receives. `HelpStyle::Ansi`
  dresses headings and the title in **bold cyan** (`ESC[1;36m` — the app's
  accent hue in the terminal's own palette, the banner's cyan and the
  pickers' selection colour, so the page belongs to the app that printed
  it), literals in **bold**, and placeholders in nothing; padding is
  measured on the plain text, so the columns line up in both. A usage
  error's `error:` is bold red (clap's). The two renderings differ by
  escapes alone — `ansi_help_strips_back_to_the_plain_page` pins that.
- **The policy is the boundary's.** `cli::colour_enabled(no_color, term)`
  is the pure rule — colour unless `NO_COLOR` is set non-empty
  (https://no-color.org) or `TERM` is `dumb` — and `startup.rs` combines it
  with `std::io::IsTerminal` on the stream being written: `--help` styles
  by stdout, a usage error by stderr. A pipe, a log file and a CI job get
  plain text without asking; a terminal gets the colour.

A **usage error** is clap's shape, not the old whole-page dump:

```
error: unrecognized argument: --frob

Usage: alter-zero [OPTIONS] [PROMPT]
       alter-zero -p [OPTIONS] [PROMPT]
       alter-zero mcp <COMMAND>
       alter-zero plugin <COMMAND>
       alter-zero update
       alter-zero herdr install

For more information, try '--help'.
```

`cli::usage_error(page, message, style, bin)` renders it — the `error:`
lead, the page's own `Usage:` block naming the command as it was run, the
pointer at `--help` — and the `mcp` page's grammar errors take the same
shape over its six usage lines, the `plugin` page's over its ten
(`docs/extensions/plugins.md` *From a shell*). Exit `2`, on stderr, as
before.

### The program's name

Every page and line that tells the user what to type names the command
**as it was run**: `cli::bin_name(argv[0])` is `argv[0]`'s basename without
the platform's executable suffix (Windows' `az.exe` is the `az` that was
typed, the suffix matched in any case), falling back to `alter-zero` when
there is none. The installer puts `az` beside `alter-zero`
(`docs/distribution/command-name.md`), so one binary answers to both, and
the name the user typed is the one sure to be on their `PATH`.

- **The pages.** `az --help` reads `Usage: az [OPTIONS] [PROMPT]`,
  `az mcp --help` is titled `az mcp`, and a usage error's `Usage:` block
  names `az`. The pages' source writes the name as a token, `{bin}`
  (`cli::PROGRAM`), that `help` and `usage_error` replace — never as the
  literal, so a path that merely contains it (`~/.alter-zero/mcp.json`)
  keeps it, and never inside a row's cell, whose width sets the page's
  columns (`the_pages_name_the_program_as_it_was_run` pins both). A usage
  error's message is printed as given: it quotes what the user typed.
- **The hints.** The exit hint (`az --resume …`), the no-terminal error,
  `--resume`'s unknown-id error, the `mcp` and `plugin` subcommands'
  next-step lines, the `update` subcommand's problem lines, the update
  card's `az update` (`docs/distribution/update.md`), a headless run's
  untrusted-hooks warning and herdr's resume command
  (`docs/cli/herdr.md`) all take the name from one boundary helper,
  `tui::startup::bin_name`. The spinner tips that show a command line
  (`Run az --continue …`) take it from `App::set_program_name`, which the
  boundary seeds from that helper (`docs/screen/tips.md`). One hint spells
  out `alter-zero`: an MCP server's sign-in hint
  (`alter-zero mcp add … --client-secret`), worded on the backend thread,
  far from the boundary, in a name every install has.
- **The version line names the package**, whatever ran it:
  `az --version` prints `alter-zero 0.x.y`, the way `rg --version` prints
  `ripgrep`, and the `update` subcommand names a release the same way.

### The pure `cli` module (src/cli.rs)

- `Cli` — the parsed invocation: `Session(SessionArgs)` (a session run —
  how to start, plus the optional prompt), `Help`, `Version`,
  `Mcp(McpCli)`, `Plugin(PluginCli)` (the `plugin` subcommands —
  `tui::plugin_cli::run` does the work, `docs/extensions/plugins.md`), `Update` (the
  `update` subcommand — `tui::update_cli::run` does the work,
  `docs/distribution/update.md`) and `HerdrInstall` (the desktop profile
  installer, `docs/cli/herdr.md`).
  `SessionArgs { start, prompt, cwd, permission_mode, system_prompt,
  append_system_prompt, print }` with
  `SessionStart::{Fresh, Continue, Resume(Option<String>)}`, `cwd` the
  `-C`/`--cwd` directory, `permission_mode` the `--permission-mode` seed,
  `system_prompt`/`append_system_prompt` each an `Option<SystemText>`
  (`Inline(String)` or `File(PathBuf)`, `docs/context/system-prompt.md`),
  and `print: Option<PrintOptions { output_format, max_turns }>` — `Some`
  for a headless run (`docs/cli/headless.md`), `None` for the TUI.
- `parse(args)` — over `std::env::args().skip(1)`: a first argument of
  `mcp`, `plugin`, `herdr` or `update` routes to that subcommand. Both
  `herdr install` and `update` reject trailing arguments. Otherwise it takes
  `--continue`/`-c`,
  `--resume [id]`/`-r [id]` (also `--resume=id`), `--help`/`-h`,
  `--version`/`-V`, one positional `[PROMPT]`, `--` before it. Anything
  else — unknown flags, a second positional, `--continue --resume`
  together, a prompt with the bare picker — is `Err(message)`; the
  boundary prints `usage_error` to stderr and exits `2`, while a
  *resolution* failure (nothing to continue, unknown id) exits `1`.
  `--resume`'s value may be a following argument or `=`-attached; a leading
  `-` on the next argument means "bare `--resume`, then that flag" (so
  `--resume --help` doesn't eat `--help` as an id).
- The headless flags (`docs/cli/headless.md`): `-p`/`--print` is a switch, so
  the prompt stays the one positional (`alter-zero -p "…"`, or none at all
  when stdin carries it); `--output-format text|json|stream-json`,
  `--max-turns <N>` (a count above 0) and `--verbose` need `-p` and are
  refused without it;
  `--permission-mode manual|edit|auto|master` and `-C`/`--cwd <DIR>` work in
  either kind of run. Every value-taking flag reads its value like
  `--resume`'s (separate or `=`-attached, never a `-`-leading next
  argument), an unknown value is refused naming the choices, any flag given
  twice is refused, and `-p` with the bare `--resume` is refused — the
  picker is a screen, so a headless run names its session. At the boundary
  `-C` is a `chdir` before anything reads the working directory, which is
  why `--continue` then looks for the newest conversation *there*.
- The system prompt flags (`docs/context/system-prompt.md`): `--system-prompt`,
  `--system-prompt-file`, `--append-system-prompt` and
  `--append-system-prompt-file` work in either kind of run and read their
  value like every value flag. A blank value is refused, and a
  dash-leading next argument is refused with a hint to attach it with `=`
  (`--append-system-prompt="-…"`). At most one of each pair is given; a
  replacement and an append combine. Two pure helpers judge a file flag's
  read: `system_prompt_file_text` turns the bytes into the text, refusing
  a file over `SYSTEM_PROMPT_FILE_MAX_BYTES` (1 MiB), not UTF-8, or blank,
  and `system_prompt_file_unreadable` words a file that could not be read.
- `help(page, style, bin)` / `usage_error(page, message, style, bin)` —
  the pages above, in either style, naming the command `bin`;
  `colour_enabled(no_color, term)` the colour rule.
- `resume_hint(bin, id, dir)` — the exit hint exactly as shown above (two
  lines, no indent). `dir` is the session's directory when the shell is not
  in it, and the command then reads `{bin} -C {dir} --resume {id}`, the
  directory quoted for a POSIX shell when it needs it
  (`docs/sessions/worktree.md`). `bin_name(arg0)` derives the printed program name from how the
  user actually invoked it (`az`, a renamed or symlinked install echoes the
  name that was run, without Windows' `.exe`), falling back to `alter-zero`
  (*The program's name*).

### The boundary (src/tui/startup.rs, main.rs)

- **Arg parsing runs in `main()`, *after* the detached-exec hook.** The hook
  must stay the first statement (invariant 1 — a helper re-exec never parses
  TUI flags; its argv is `__alter-zero-detached-exec {cmd}`), and the CLI
  work touches no terminal state, so `--help`/errors print to a normal
  cooked-mode stdio and exit before the tokio runtime boots.
- **An interface that cannot start says what to do instead.** When
  `InlineViewport::init` fails — no terminal to open (cron, CI, a pipe), or
  one that never answers the cursor query — `tui_main` prints
  `cli::no_terminal_error` to stderr (the cause, then `{bin} -p "your
  prompt"`) and exits 1, where it used to end on the `io::Error`'s Debug
  form. `init` unwinds the modes it set before it returns the error.
- **A launch that fails before it starts says so once.** The working
  directory, the session to reopen and a headless run's prompt are resolved
  by one `prepare` step whose failures come back as a `Halt` — a usage error
  (the usage block, exit 2) or a failure with its message (exit 1) — and
  `resolve_cli` prints it: as text for the TUI, through
  `headless::not_started` for a headless run, so `--output-format json`
  still hands a script its result object (`docs/cli/headless.md`).
- **A system prompt file is read in `prepare`, after `-C`**, so a relative
  path names a file in the run's directory. The read is bounded at
  `cli::SYSTEM_PROMPT_FILE_MAX_BYTES`, and a file that cannot be read, is
  over the cap, is not UTF-8 or is blank is a failure (exit 1) before the
  terminal is touched. The texts ride `Startup::system_prompt`, a
  `SystemPromptFlags { replace, append }`, to the one place the prompt is
  composed (`tui::config::system_prompt`, `docs/context/system-prompt.md`).
- **Flags resolve to a `Startup` before `InlineViewport::init`** —
  `Startup { session: Option<StartupSession>, prompt: Option<String>,
  permission_mode, print, system_prompt }`, fail fast, no TUI flash:
  - `--continue`: `list_sessions(root, None, Titles::Skip)` (the `/resume`
    scan — eligibility included, so a session you never typed into doesn't
    continue — of the heads alone: no row shows a thread title, so no tail
    is read) filtered by `session::latest_for_cwd` against
    `cwd.display()` — the same verbatim string the recorder writes and the
    picker's `Cwd` filter compares. No match → stderr + exit 1.
  - `--resume {id}`: the finder above. No match → stderr + exit 1.
  - The chosen conversation's lock is taken **before** its file is read
    (`docs/sessions/session-lock.md`). Held by another alter-zero, a headless
    run fails here: `This conversation is open in another app (session {id}).
    Close it there and try again.`, exit 1, the id taken from the file's name
    (`open_elsewhere_refusal`). The TUI goes on, to show it read-only.
  - The chosen file is read + parsed **here**; an unreadable/foreign file is
    the same fail-fast error. `StartupSession::Load` carries a
    `LoadedSession { path, rollout, lock }` into `run()`, so the in-TUI path
    cannot fail.
  - bare `--resume` → `StartupSession::Picker`.
  - the prompt rides along untouched; the grammar already refused the one
    combination (`Picker` + prompt) that has no sound meaning.
- **`run(term, startup)` → `Session::bootstrap` applies the directive
  before the first frame:**
  - `Load`: mirrors the picker's `ResumeSession` arm — restore the cwd to
    the session's final checkpoint (backup snapshot first, unknown commits
    no-op; `docs/sessions/checkpoint.md`), `app.load_session(items)`, recorder
    `adopt` (same file accumulates, torn-tail repair included), **the
    session's model restored** from the file's newest `model` record
    (`docs/sessions/session-model.md` — the directory's `config.json` entry seeds a
    *new* session only; an `ALTER_ZERO_MODEL`/`ALTER_ZERO_PROVIDER` pin
    still outranks the record for the run) — then
    commits the loaded conversation to scrollback at the boundary: the
    header banner, a blank, and `ui::repaint_lines(history, width,
    RESIZE_REFLOW_MAX_ROWS)` through the normal `insert_before` pipeline.
    **No `Purge` at startup**: a fresh launch must not wipe the user's
    terminal scrollback (the picker's mid-session purge exists to drop the
    *previous conversation's* rows; at startup there is none), and
    `insert_before` is exactly how the header already lands. A restore
    that actually moved files raises the usual toast. With the lock held
    elsewhere, `show_read_only` loads the transcript instead, with nothing
    restored or adopted, and opens the open-elsewhere notice; a `[PROMPT]`
    waits in the composer until `r` takes the conversation.
  - `Picker`: the `OpenResumePicker` arm verbatim (scan → open →
    `enter_overlay` → paint) before the loop. The header banner is queued
    first, as on every launch (`paint_first_frame`), and waits under the
    overlay: closing the picker flushes it through the ordinary overlay
    return, so it lands once (and quitting straight from the picker exits
    through the same return), while resuming a session purge-rebuilds —
    the reflow drops the queue and re-emits the banner itself
    (`ui::banner_tail`).
  - then the prompt, if any: `submit_startup_prompt` as described above —
    the last thing `bootstrap` does, after the first frame is scheduled.
- **The exit hint:** `run()` returns `Option<String>` — the recorder's
  active session id, only when `app.history` is non-empty (codex's deferred
  create means an empty session has no file, no id, and prints nothing;
  a `/clear`ed-then-idle session likewise). `tui_main` prints it **after**
  `term.restore()` so the two lines land below the box in normal terminal
  flow, through `cli::resume_hint` with the invoked bin name. `main` reads
  the working directory before `-C` applies, and passes the directory the
  session ended in when it differs: after `-C` or a `/worktree` switch the
  shell is still where it was, and `--resume` resumes where it is run. A run
  that errored out surfaces its error instead (no hint). If a hangup
  prevents the restore, the hint is skipped. A write failure while printing
  the hint also returns an I/O error.

## Known divergences from Claude Code

- **Ids are the recorder's hex stamps, not UUIDs** — same length class, same
  copy-paste ergonomics, no new dependency; old rollout files keep working
  because nothing re-mints ids. Unique-prefix matching is a convenience
  Claude doesn't offer; ambiguity is an error, so it can't misfire.
- **`--continue` is cwd-scoped by the meta line's verbatim cwd string**
  (the picker's `Cwd` filter rule, `docs/sessions/resume.md`) — a session recorded
  through a symlinked path won't match its canonical twin.
- **The hint prints on every quit with history** (Claude gates some exits);
  it is plain stdout after restore, so it scrolls away naturally and never
  enters the transcript, the recorder, or the model's context.
- **`[PROMPT]` doubles as `-p`'s input**, as Claude Code's does — and stdin
  joins it the way codex joins them, in a tagged `<stdin>` block
  (`docs/cli/headless.md`). `--fork-session` and `--session-id` stay out of
  scope.
- **The help page is titled and coloured.** commander's page opens on
  `Usage:`; ours opens on the product name and the description, cargo's
  ordering, in the app's cyan where commander's is plain.

## Testing

- `cli`: `parse` — bare/`-c`/`--continue`, `--resume` with and without id
  (separate, `=`-attached, `-r`), a following flag not eaten as an id,
  help/version, unknown flag / `-c -r` conflicts as errors; the prompt —
  alone, before and after a flag, after `--` (a dash-leading one), with
  `-c` and `-r {id}`; a second positional as an error carrying the quote
  hint; a blank prompt refused; a prompt with the bare picker refused;
  `--resume "x y"` still an id. The help — the plain main page pinned
  line for line, every line under 80 columns with no trailing blanks, the
  title `Alter Zero` first, the `mcp` page's title and six usage lines;
  the ANSI rendering stripped of escapes equal to the plain one, the
  title/headings carrying the heading escape and `alter-zero` the bold
  one; `usage_error`'s three-part shape; every page and usage error
  rendered for `az` naming `az` and keeping `~/.alter-zero/mcp.json`, no
  token left and none in a row's cell, a typed message left as given;
  `colour_enabled`'s three rules; `resume_hint` matches the printed shape;
  `bin_name` basenames a path, drops an injected executable suffix in any
  case (`strip_exe_suffix`) and falls back on `None`/empty. The system prompt flags parse to
  `SystemText` separate and `=`-attached, combine across the pairs, and
  refuse a pair, a repeat, a missing or blank value and a dash-leading one
  (with its hint); the file helpers' four outcomes; the page's long-cell
  rule leaving the `mcp` page unchanged (`docs/context/system-prompt.md`).
- `session`: `rollout_file_id` round-trips the id `rollout_rel_path` embeds
  (dashed ids included), rejects foreign/stampless names; `latest_for_cwd`
  picks the newest `updated_secs` among matching-cwd rows only, `None`
  otherwise.
- `tests/cli_help.rs` (the real binary, `CARGO_BIN_EXE_alter-zero`,
  offline): a piped `--help` is byte-for-byte `help(Main, Plain)` — no
  escapes off a tty — and `mcp --help` the `Mcp` page; `--version` prints
  `alter-zero {version}`; a grammar error exits 2 with the `error:` shape
  on stderr and an empty stdout; two positionals name the second with the
  quote hint; a prompt with the bare picker is refused; a system prompt
  flag with no value, both flags of a pair, or a blank value exits 2, and
  a `-file` flag naming a file that cannot be read exits 1 with its line
  before any interface starts. Run through a link named `az` (Unix), every
  page and usage error names `az` — one found after parsing included —
  while `--version` still prints `alter-zero {version}`;
  `tests/plugin_cli.rs` checks the `plugin` page and its next-step lines
  the same way.
- `scripts/smoke.sh` Phase 61 (the I/O boundary): quitting a session that
  recorded a turn prints `Resume this session with:` + a `--resume {id}`
  line whose id names the rollout file; `--continue` relaunches straight
  into the old conversation (no picker) and appends to the same file;
  `--resume {id}` does the same by id; bare `--resume` boots into the
  picker; quitting an *empty* session prints no hint; `--continue` in a
  fresh cwd fails fast with exit 1 and no TUI. **Phase 108**: `alter-zero
  "hello there"` boots straight into the turn — the `❯` bubble, the
  streamed reply and `Done for` with no key pressed — and its quit prints
  the hint; `--resume {id} "again please"` reloads the transcript and runs
  the prompt as the next turn in the same rollout file; `-c "…"` likewise;
  `--help` on the pane's tty opens on `Alter Zero`, carries `[PROMPT]`,
  and is coloured (the raw pane holds the bold-cyan escape) while the same
  page through a pipe holds none; a usage error prints the clap-shaped
  trailer and exits 2. **Phase 162**: launched with `--system-prompt-file`
  and `--append-system-prompt` against a stub provider, the request opens
  on the file's text, then the appended line, then `## Environment`
  (`docs/context/system-prompt.md`). **Phase 180**: `--continue` on a
  conversation another instance runs shows it read-only under the
  open-elsewhere notice, and a headless `-p -c` on it exits 1 with the
  refusal, which names the conversation (`docs/sessions/session-lock.md`).
- `scripts/live_smoke.sh` Phase L4: against a real provider, the prompt
  shortcut's turn streams and settles, and `--resume {id} "…"` continues
  it.
