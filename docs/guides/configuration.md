# Configure Alter Zero

Most of Alter Zero is configured from inside the app, with `/settings`,
`/theme`, `/model` and friends, and remembered for you. This page covers where
that is kept, what is remembered per directory, every setting, giving the
agent instructions for a project, what a repository can configure, and the
environment variables for one-off changes.

## Where everything lives

Alter Zero keeps its configuration in `~/.alter-zero/`: under `$HOME` on
Linux and macOS, and `%USERPROFILE%` on native Windows. Set
`ALTER_ZERO_CONFIG_DIR` to use another folder instead. On Windows, keep it
in a directory only you can access; files inherit its access permissions.

If no home or config directory is available, Alter Zero does not use the
working directory for credentials. Set the key in the process environment
or point `ALTER_ZERO_ENV_FILE` at an explicit credential file.

| Path | What it holds |
| --- | --- |
| `.env` | Keys and sign-in tokens saved by `/login` |
| `providers.toml` | Providers you've added yourself |
| `tools.toml` | [Built-in tool defaults](#built-in-tool-defaults) and [web providers](#web-search-and-page-retrieval) |
| `config.json` | The model chosen with `/model`, with its thinking level and speed tier, per directory |
| `settings.json` | `/settings` choices, per directory |
| `permissions.json` | The permission mode and "don't ask again" rules, per directory |
| `skills.json` | Skills turned off with `/skills`, per directory |
| `theme.json`, `mascot.json`, `spinner.json` | Your appearance choices |
| `resume.json` | Whether the `/resume` picker shows one line or two for each conversation, per directory |
| `trust.json` | Which hooks you trust and which project MCP servers you enabled |
| `secrets.json` | Values stored with `/secrets`, readable only by you |
| `hooks.json`, `mcp.json`, `mcp-auth.json` | Your hooks, your MCP servers, and their sign-in tokens |
| `skills/`, `agents/` | Your skills and agent definitions, including the built-in ones |
| `plugins.json`, `plugins/` | Marketplaces and installed plugins |
| `sessions/` | Saved conversations |
| `history.jsonl` | What you've typed, for **↑** and **Ctrl+R** |
| `checkpoints/` | File snapshots, for directories with checkpoints on |
| `image-cache/`, `generated_images/` | Pasted and generated images |
| `model-cache/` | Model lists, kept for an hour; safe to delete |
| `telemetry.json`, `update.json`, `tips.json` | The telemetry, update check and tips switches, and their state |

Alter Zero writes no log files. Temporary files for each session go to
`$TMPDIR/alter-zero-<uid>/`, or under `/tmp`.

## What is remembered per directory

Many choices are kept for the directory you started Alter Zero in, so each
project keeps its own. "Directory" means the exact folder: `~/app` and
`~/app/src` are remembered separately. Moving into another checkout with
`/worktree` keeps them: the session goes on with the choices of the directory
you started in, and a change you make there is saved for it.

| Remembered per directory | Remembered for you everywhere |
| --- | --- |
| The model, thinking level and speed tier | Sign-ins and API keys |
| `/settings` choices, except the three on the right | The theme |
| Permission mode and rules | **Show tips**, **Update check** and **Telemetry** |
| Skills, MCP servers and plugins turned off there | Secrets |
| Mascot, spinner, and one line or two per conversation in `/resume` | Input history |

A directory you open for the first time starts with your most recent model,
mascot, spinner and `/resume` layout. Its `/settings` start from your defaults (see below).
There is no reset command: to forget a directory's choices, delete its entry
under `"projects"` in the files above.

## Change settings

`/settings` lists every setting with its current value. Type to search,
**Enter** or **Space** steps the highlighted setting to its next value, and
**Esc** closes. A change applies at once and is kept.

| Setting | Default | Other values | What it does |
| --- | --- | --- | --- |
| Hide thinking | `false` | `true` | Collapse the model's reasoning instead of streaming it |
| Verbose output | `false` | `true` | Give every read, search, command and scratchpad edit its own cell |
| Show images | `true` | `false` | Draw pasted screenshots and image reads as pictures |
| Image width | `120` | `60`, `80` | Widest picture, in columns |
| Auto-resize images | `true` | `false` | Shrink large images to fit 2000×2000 before sending them |
| Animate mascot | `true` | `false` | Let the banner mascot move while the conversation is empty |
| Thread title | `true` | `false` | Name the conversation on the input box's top border, asking the model after each message you send, and list conversations by that name in `/resume` ([Everyday use](everyday-use.md#the-conversations-title)) |
| Error retry | `3` | `0`, `1`, `2`, `5`, `10` | Retries for a failed request; `0` also stops waiting for a lost connection |
| Tools | `true` | `false` | Offer the agent its tools. Off, it can only talk |
| Permission mode | `auto` | `manual`, `edit`, `master` | The same switch as **Shift+Tab** |
| Checkpoints | `false` | `true` | Snapshot files each turn so a rewind restores them |
| Auto compact | `true` | `false` | Summarize the conversation as the context window fills |
| Project docs | `true` | `false` | Send the project's `AGENTS.md` with every request |
| Hooks | `true` | `false` | Run your trusted hooks |
| Skills | `true` | `false` | Offer the agent your skills |
| MCP | `true` | `false` | Connect your MCP servers |
| Image generation | `true` | `false` | Offer image generation, which needs a ChatGPT sign-in |
| Web search | `true` | `false` | Let the agent search for public sources with `websearch` |
| Web fetch | `true` | `false` | Let the agent read public URLs with `webfetch` |
| Tool search | `auto` | `on`, `off` | Leave MCP tool descriptions out of requests until the agent searches for them: `auto` once they outgrow 10,000 tokens or 5% of the context window ([Using MCP servers](using-mcp-servers.md#when-your-servers-have-many-tools)). With a provider that loads tools itself, it also holds back a few built-in helper tools until the agent needs them |
| Temperature | `default` | `0.0`, `0.3`, `0.5`, `0.7`, `1.0` | Sampling temperature; `default` sends none |
| Max tool calls | `0` | `5`, `10`, `20`, `50`, `100` | Stop a turn after this many tool calls; `0` means no limit |
| Ask timeout | `10m` | `5m`, `20m`, `30m`, `1h`, `never` | How long a question from the agent waits for you |
| Show tips | `true` | `false` | A tip under the status line during long turns |
| Update check | `true` | `false` | The daily check for a new release ([Updating](updating.md#the-update-notice)) |
| Telemetry | `true` | `false` | The anonymous daily ping ([below](#telemetry)) |

A value marked `(unavailable)` can't be changed in this session, usually
because something it needs is missing: checkpoints need `git` and a project
directory, image generation needs a ChatGPT sign-in, and **Hooks**, **Skills**
and **MCP** need something configured. Checkpoints are not available on
native Windows; saving and resuming conversations still works. An environment
variable that sets a row for one run can also make it unavailable to change.

Settings are stored in `~/.alter-zero/settings.json`. Its top-level keys are
the defaults a new directory starts from, and `projects` holds each
directory's choices. Edit the top-level keys by hand to change the defaults:

```json
{
  "hide_thinking": true,
  "projects": {
    "/home/me/work/api": { "hide_thinking": true, "checkpoints": true }
  }
}
```

## Built-in tool defaults

To change a default for all projects, create `~/.alter-zero/tools.toml`
and restart Alter Zero. If you set `ALTER_ZERO_CONFIG_DIR`, put the file
there instead. The main agent and its subagents share these defaults.
Use `/settings` to control which tools are available in each directory.

Copy just the sections and fields you want to change. For example, to
read 500 lines at a time, you only need these two lines.

```toml
[read]
max_lines = 500
```

| Section | Setting | Default | Accepted values |
| --- | --- | --- | --- |
| `[bash]`, `[powershell]` | `timeout_seconds` | `120` | 1–600 seconds to wait for a new command |
| `[bashwait]`, `[powershellwait]` | `wait_seconds` | `120` | 0–600 seconds to wait for a running command |
| `[read]` | `max_lines` | `2000` | Any positive integer, for text files |
| `[agent]` | `run_in_background` | `true` | `true` to continue immediately or `false` to wait for the agent |
| `[agentoutput]` | `wait_seconds` | `0` | 0–600 seconds to wait for an agent to finish |
| `[imagegen]` | `quality` | `"auto"` | `"auto"`, `"low"`, `"medium"`, `"high"` |
| `[imagegen]` | `size` | `"auto"` | `"auto"`, `"1024x1024"`, `"1024x1536"`, `"1536x1024"` |

When a shell wait expires, the command keeps running. A `wait_seconds` of
`0` checks for results and returns immediately. An explicit tool argument
such as `wait` or a file read's `limit` overrides the default for that call.
Image size and quality apply to both generation and editing.

Alter Zero reads the file only from your configuration folder. If it
can't read or validate the file, both web tools stay off and the other
tools use their built-in defaults. Correct the file and restart.

## Web search and page retrieval

Ask the agent to find the latest release of a library and check what changed.
**WebSearch** returns links and snippets. **WebFetch** reads the pages the
agent selects. You can also give it a public URL directly. Use **Ctrl+O** to
inspect the results and see which pages were cut short or failed.

Both tools work without a key, Python, a skill or a configured MCP server.
By default they try **Keenable** first. A temporary failure or rate limit
can send the query or unresolved URLs to **Exa**. This also applies when
your language model runs locally.
Switch either tool off in `/settings` for this directory, or turn off
**Tools** to withdraw both along with the other tools.

**Review the recipients before sending.** When a tool lists more than one
provider, Alter Zero needs [your approval](permissions-and-safety.md)
before the first request, even in `auto` and `master`. One approval covers
the query or URL list and every possible recipient in order. You can save
that decision for the same tool and provider order in this directory.
Headless runs need a saved approval for such calls.

These are the web defaults in [`tools.toml`](#built-in-tool-defaults).

```toml
[websearch]
providers = ["keenable", "exa"]
max_results = 10

[webfetch]
providers = ["keenable", "exa"]
max_chars = 20000
```

A list replaces that tool's entire provider list. Use at least one provider
and list each name only once. To restrict both tools to Keenable, set
`providers = ["keenable"]` under **both** headings. If you change only
`[websearch]`, page reads still use the full default list. A tool with one
provider follows your ordinary permission mode.

| Provider name | Operations | Optional key variable |
| --- | --- | --- |
| `keenable` | Search and fetch | `KEENABLE_API_KEY` |
| `exa` | Search and fetch | `EXA_API_KEY` |
| `parallel` | Search and fetch | `PARALLEL_API_KEY` |
| `tavily` | Search and fetch | `TAVILY_API_KEY` |
| `jina` | Fetch only | `JINA_API_KEY` |

Set a provider's key in the environment or your private `.env` file.
Keep keys out of `tools.toml` and prompts. Requests using a key count
against that provider's account. Your model's `ALTER_ZERO_API_KEY` is
never used for these requests.

Keep private information and signed links out of searches and URLs.
Providers receive the full query string of each URL. An empty search,
denial or cancellation stops the call.

The agent can override `max_results` (1–50) or `max_chars` (1–100,000)
for one call. WebFetch accepts any number of URLs that fit within 64 KiB
of tool arguments, up to 4,096 bytes per URL. It removes duplicates and
splits long lists into batches. All batches and attempts share one
30-second deadline and one `max_chars` budget for page text.
Titles, links and notices are outside that budget. The tool marks excerpts
and cuts, and can return readable pages alongside errors for the others. See
[native web tools](../tools/web.md) for provider and security details.

## Change how it looks

| Command | Choose | Kept |
| --- | --- | --- |
| `/theme` | The colour theme, previewed on a sample conversation | For you, everywhere |
| `/mascot` | The banner's animated mascot | Per directory |
| `/spinner` | The status line's spinner, each one animating in the list | Per directory |

Each picker can be searched; **Enter** chooses and **Esc** cancels.

**Themes:** `mocha` (the default), `macchiato`, `frappe` and `latte` (the
Catppuccin flavours; `latte` is for light terminals), `onedark`, `dracula`,
`nord`, `gruvbox`, `solarized`, `monokai`, and `ansi`, which uses your
terminal's own 16 colours so the app follows your terminal's theme. A theme
colours the interface and the code highlighting together.

**Mascots:** `crest` (the default), `bloom`, `sprout`, `twin`, `skiter` and
`gem`. Each makes its own entrance when Alter Zero opens (the crest rolls
in as an egg and bursts out of it), and the `/mascot` preview plays it.
**Spinners:** `gravity` (the default), `comet`, `wave`, `sparkle`, `dots`,
`blocks`, `pulse`, `bars` and `line`.

`NO_COLOR` doesn't change the app's colours; it only affects `--help`. Choose
the `ansi` theme to match your terminal instead.

## Give the agent project instructions

An `AGENTS.md` file tells the agent how your project works: how to build and
test it, its conventions, what to avoid. Alter Zero sends it with every
request.

- **Write one with `/init`.** The agent explores the repository and writes an
  `AGENTS.md` of a few hundred words: the layout, the build and test commands,
  coding style, testing, and commit conventions. It won't overwrite an
  existing `AGENTS.md`; to revise one, ask the agent directly.
- **Which files are read:** `AGENTS.md` in each directory from the repository
  root (the folder holding `.git`) down to the directory you started in, root
  first, so a guide in a subfolder adds to the one at the root. Outside a Git
  repository, only the current directory's is read.
- **A private override:** an `AGENTS.override.md` is read instead of the
  `AGENTS.md` beside it. Keep it out of Git for personal instructions.
- **Size:** all the files share a budget of 32 KiB. Files are read root first,
  so the ones nearest your directory are cut if the budget runs out.
  `ALTER_ZERO_PROJECT_DOC_MAX_BYTES` changes the budget.
- **Changes apply on your next message,** with no restart. **Ctrl+D** shows
  exactly what was sent.
- **Not read:** `CLAUDE.md`, and any `AGENTS.md` in your home or
  `~/.alter-zero/`. If you also use Claude Code, keep the instructions in
  `AGENTS.md` and make `CLAUDE.md` a one-line file that says `@AGENTS.md`.
- **Subagents** don't receive `AGENTS.md`; put what they need in the
  instructions they're given.

Turn **Project docs** off in `/settings` to stop sending the files for a
directory.

## What a repository can configure

A project can carry its own configuration, which Alter Zero reads when you work
in it:

| In the repository | What it adds | Runs only after you approve it |
| --- | --- | --- |
| `AGENTS.md`, `AGENTS.override.md` | Instructions for the agent | No |
| `.alter-zero/skills/`, `.agents/skills/`, `.claude/skills/` | Skills | No |
| `.alter-zero/agents/` | Agent definitions | No |
| `.alter-zero/hooks.json` (at the root) | Hooks | Yes, in the startup review |
| `.alter-zero/mcp.json` or `.mcp.json` (at the root) | MCP servers | Yes, in the startup review |
| `.agents/plugins/marketplace.json` | A plugin marketplace, listed in `/plugins` | Plugins install only when you choose |

Skills and agent definitions are instructions and can't run anything on their
own, so they need no approval. A project can't change your providers, your
settings or your permission rules. Neither `providers.toml` nor `tools.toml`
is loaded from a project. `ALTER_ZERO_PROJECT_CONFIG=0` ignores a project's hooks and MCP
servers for a run.

## Environment variables

A variable applies to the run you start with it and is never saved. Switches
are turned off with `0`, `false`, `no` or `off`. A relative path is read from
the folder the run started in (the `-C` folder, if you gave one), and stays
there when `/worktree` moves the session to another checkout.

**Where things are kept**

| Variable | What it sets |
| --- | --- |
| `ALTER_ZERO_CONFIG_DIR` | The whole configuration folder, instead of `~/.alter-zero` |
| `ALTER_ZERO_ENV_FILE` | The key file, instead of `.env` there |
| `ALTER_ZERO_SESSIONS_DIR` | Where conversations are saved |
| `ALTER_ZERO_HISTORY_FILE` | The input history file |
| `ALTER_ZERO_CHECKPOINTS_DIR` | Where checkpoint snapshots go |
| `ALTER_ZERO_WORKTREES_DIR` | Where `/worktree` makes new worktrees ([Sessions](saving-and-resuming.md#work-in-a-separate-worktree)) |
| `ALTER_ZERO_SKILLS_DIR` | The one folder skills are read from, replacing every other location |
| `ALTER_ZERO_AGENTS_DIR` | The one folder agent definitions are read from |
| `ALTER_ZERO_PLUGINS_DIR` | Where plugins are kept |
| `ALTER_ZERO_HOOKS_FILE`, `ALTER_ZERO_MCP_FILE` | Your hooks and MCP files |
| `ALTER_ZERO_PROVIDERS_FILE` | A providers file used **instead of** the built-in providers |
| `ALTER_ZERO_SCRATCHPAD_DIR` | The session scratch folder |

**The model**

| Variable | What it sets |
| --- | --- |
| `ALTER_ZERO_PROVIDER`, `ALTER_ZERO_MODEL` | The provider and model ([Connect a model](connecting-models.md#connect-with-environment-variables)) |
| `ALTER_ZERO_API_KEY` | A key tried for any model provider that has none of its own |
| `ALTER_ZERO_CONTEXT_WINDOW` | The model's context window, in tokens, when the provider doesn't report it |
| `ALTER_ZERO_TEMPERATURE` | The sampling temperature |
| `ALTER_ZERO_CLASSIFIER_MODEL` | The model `auto` mode's reviewer uses, from the same provider |
| `ALTER_ZERO_THREAD_TITLE_MODEL` | The model that names the conversation, from the same provider |
| `ALTER_ZERO_SYSTEM_PROMPT` | A system prompt replacing the built-in one |
| `ALTER_ZERO_CA_FILE` | Extra certificate authorities, as a PEM file |
| `ALTER_ZERO_DUMMY=1` | Run the offline demo |

**Settings for one run**

| Variable | Setting |
| --- | --- |
| `ALTER_ZERO_PERMISSION_MODE` | Permission mode: `manual`, `edit`, `auto` or `master` |
| `ALTER_ZERO_PERMISSIONS=0` | [Disables the permission gate](permissions-and-safety.md#turning-the-gate-off) and refuses web calls with multiple providers |
| `ALTER_ZERO_SHOW_THINKING=0` | Hide thinking |
| `ALTER_ZERO_VERBOSE` | Verbose output |
| `ALTER_ZERO_TOOLS` | Tools |
| `ALTER_ZERO_CHECKPOINTS` | Checkpoints |
| `ALTER_ZERO_HOOKS`, `ALTER_ZERO_SKILLS`, `ALTER_ZERO_MCP` | Hooks, Skills, MCP |
| `ALTER_ZERO_IMAGEGEN` | Image generation |
| `ALTER_ZERO_WEBSEARCH`, `ALTER_ZERO_WEBFETCH` | Web search, Web fetch |
| `ALTER_ZERO_TOOL_SEARCH` | Tool search: `auto`, `on` or `off` |
| `ALTER_ZERO_PROJECT_DOC_MAX_BYTES` | The `AGENTS.md` budget; `0` turns Project docs off |
| `ALTER_ZERO_ASK_TIMEOUT_SECS` | Ask timeout, in seconds; `0` waits forever |
| `ALTER_ZERO_TIPS`, `ALTER_ZERO_MASCOT_ANIMATION` | Show tips, Animate mascot |
| `ALTER_ZERO_THREAD_TITLE` | Thread title |
| `ALTER_ZERO_TELEMETRY=0`, `ALTER_ZERO_UPDATE_CHECK=0` | No telemetry ping, no update check |

**Features and limits**

| Variable | What it does |
| --- | --- |
| `ALTER_ZERO_PROJECT_CONFIG=0` | Ignore the project's hooks and MCP servers |
| `ALTER_ZERO_PLUGINS=0` | Load no plugins |
| `ALTER_ZERO_SCRATCHPAD=0` | No session scratch folder |
| `ALTER_ZERO_HERDR=0` | Don't report status to herdr |
| `ALTER_ZERO_CHECKPOINT_MAX_FILES`, `ALTER_ZERO_CHECKPOINT_MAX_BYTES` | Size limits for checkpoints; `0` means none |
| `ALTER_ZERO_MCP_STARTUP_TIMEOUT_MS`, `ALTER_ZERO_MCP_TOOL_TIMEOUT_MS` | MCP timeouts |
| `ALTER_ZERO_IMAGE_CACHE_MAX_BYTES` | The pasted-image cap, 512 MiB by default; `0` means none |
| `ALTER_ZERO_HEADLESS_AGENT_WAIT_SECS` | How long `-p` waits for background subagents |

**The terminal**

| Variable | What it does |
| --- | --- |
| `ALTER_ZERO_IMAGES=0` | Never draw pictures |
| `ALTER_ZERO_IMAGE_PROTOCOL` | Force `kitty`, `iterm2`, `sixel` or `halfblocks` pictures |
| `ALTER_ZERO_IMAGE_CELL_SIZE` | The terminal's cell size in pixels, such as `9x18`, when it reports it wrongly |
| `ALTER_ZERO_HYPERLINKS=0` | Don't make links clickable |
| `ALTER_ZERO_LINK_TARGETS` | `show` to always print link addresses, `hide` to show only their labels |
| `ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT=1` | Don't ask the terminal to report Shift+Enter; use it if keys misbehave |

Alter Zero also follows `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and
`NO_PROXY` for its network requests, `SSL_CERT_FILE` for extra certificates,
`DO_NOT_TRACK=1` to turn telemetry off, and `TMPDIR` for temporary files.

## Telemetry

Once a day, Alter Zero sends one anonymous ping so its users can be counted: a
random install id, the app version, the operating system (with the Linux
distribution) and its version, and the CPU architecture. The collector records
the country the request came from, but not the IP address. Your prompts,
files, paths, keys, models and usage are never sent. A notice explains this
before the first ping, and print-mode runs never send it.

To turn it off, set **Telemetry** to `false` in `/settings`, which is kept for
every directory, or set `ALTER_ZERO_TELEMETRY=0` or `DO_NOT_TRACK=1`.
[`TELEMETRY.md`](../../TELEMETRY.md) shows the exact payload, how to check it
yourself, and what the daily update check sends.

## Working inside herdr

In a [herdr](https://herdr.dev) pane, Alter Zero reports whether it is working,
waiting for you, or done, so herdr's sidebar can show it, and a herdr that
restarts reopens the conversation. There is nothing to set up. Set
`ALTER_ZERO_HERDR=0` to stop it.

## Related

- [Permissions and safety](permissions-and-safety.md): the permission mode,
  rules and the startup review.
- [Skills](using-skills.md), [Subagents](using-subagents.md),
  [Hooks](using-hooks.md) and [MCP servers](using-mcp-servers.md): the files
  under `~/.alter-zero/` and `.alter-zero/` in detail.
- [docs/config/settings.md](../config/settings.md): how settings are built.
