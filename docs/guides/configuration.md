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
| `.env` | Keys and sign-in tokens saved by `/login` and removed by `/logout` |
| `providers.toml` | Providers you've added yourself |
| `config.json` | The model chosen with `/model`, with its thinking level and speed tier, per directory |
| `settings.json` | `/settings` choices, per directory |
| `permissions.json` | The permission mode and "don't ask again" rules, MCP servers' skills included, per directory |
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
| `telemetry.json`, `update.json`, `announcements.json`, `tips.json` | The telemetry, update check, announcements and tips switches, and their state |

Alter Zero writes no log files. Temporary files for each session go to
`$TMPDIR/alter-zero-<uid>/`, or under `/tmp`.

## What is remembered per directory

Many choices are kept for the directory you started Alter Zero in, so each
project keeps its own. "Directory" means the exact folder: `~/app` and
`~/app/src` are remembered separately. Moving into another checkout with
`/worktree`, or within the same git repository with `/cd`, keeps them: the
session goes on with the choices of the directory you started in, and a change
you make there is saved for it. `/cd` to anywhere else
[uses the choices of that directory](saving-and-resuming.md#move-to-another-directory).

| Remembered per directory | Remembered for you everywhere |
| --- | --- |
| The model, thinking level and speed tier | Sign-ins and API keys |
| `/settings` choices, except the four on the right | The theme |
| Permission mode and rules | **Show tips**, **Update check**, **Announcements** and **Telemetry** |
| Skills, MCP servers and plugins turned off there | Secrets |
| Mascot, spinner, and one line or two per conversation in `/resume` | Input history |

A directory you open for the first time starts with your most recent model,
mascot, spinner and `/resume` layout. Its `/settings` start from your defaults (see below).
There is no reset command: to forget a directory's choices, delete its entry
under `"projects"` in the files above.

## Change settings

`/settings` lists every setting with its current value and, for the highlighted
one, the values it can take: the one in force is lit, and the default is marked.
Type to search. **←/→** move the highlighted setting along its values, **Enter**
or **Space** steps it to the next one, and **Esc** closes. A change applies at
once and is kept.

| Setting | Default | Other values | What it does |
| --- | --- | --- | --- |
| Hide thinking | `on` | `off` | Leave out the model's reasoning. Set to `off`, it streams as it arrives, then collapses to a `Thought for …` line that **Ctrl+O** expands |
| Verbose output | `off` | `on` | Give every read, search, command and scratchpad edit its own cell |
| Show images | `on` | `off` | Draw pasted screenshots and image reads as pictures |
| Image width | `120` | `60`, `80` | Widest picture, in columns |
| Auto-resize images | `on` | `off` | Shrink large images to fit 2000×2000 before sending them |
| Animate mascot | `on` | `off` | Let the banner mascot move while the conversation is empty |
| Thread title | `on` | `off` | Name the conversation on the input box's top border, asking the model after each message you send, and list conversations by that name in `/resume` ([Everyday use](everyday-use.md#the-conversations-title)) |
| Terminal title | `thread + project` | `thread only`, `off` | Name the terminal tab or window. The default shows just the project until the conversation has a title or while **Thread title** is off |
| Error retry | `3` | `0`, `1`, `2`, `5`, `10` | Retries for a failed request; `0` also stops waiting for a lost connection |
| Tools | `on` | `off` | Offer the agent its tools. Off, it can only talk |
| Permission mode | `auto` | `manual`, `edit`, `master` | The same switch as **Shift+Tab** |
| Checkpoints | `off` | `on` | Snapshot files each turn so a rewind restores them |
| Auto compact | `on` | `off` | Summarize the conversation as the context window fills |
| Auto recap | `5m` | `10m`, `30m`, `1h`, `never` | How long you are away before you are told where the work stands ([Everyday use](everyday-use.md#catch-up-after-a-break)) |
| Prompt suggestions | `on` | `off` | Suggest your next message in the empty input box after each reply, asking the model for it ([Everyday use](everyday-use.md#take-the-suggested-message)) |
| Project docs | `on` | `off` | Send the project's `AGENTS.md` with every request |
| Hooks | `on` | `off` | Run your trusted hooks |
| Skills | `on` | `off` | Offer the agent your skills |
| MCP | `on` | `off` | Connect your MCP servers |
| Image generation | `on` | `off` | Offer image generation, which needs a ChatGPT sign-in |
| Tool search | `auto` | `on`, `off` | Leave MCP tool descriptions out of requests until the agent searches for them: `auto` once they outgrow 10,000 tokens or 5% of the context window ([Using MCP servers](using-mcp-servers.md#when-your-servers-have-many-tools)). With a provider that loads tools itself, it also holds back a few built-in helper tools until the agent needs them |
| Temperature | `default` | `0.0`, `0.3`, `0.5`, `0.7`, `1.0` | Sampling temperature; `default` sends none |
| Max tool calls | `no limit` | `5`, `10`, `20`, `50`, `100` | Stop a turn after this many tool calls |
| Ask timeout | `10m` | `5m`, `20m`, `30m`, `1h`, `never` | How long a question from the agent waits for you |
| Announcements | `on` | `off` | News and questions from the Alter Zero team, on a line above the input box ([Everyday use](everyday-use.md#answer-the-alter-zero-teams-questions)). Needs **Telemetry** on |
| Show tips | `on` | `off` | A tip under the status line during long turns |
| Update check | `on` | `off` | The daily check for a new release ([Updating](updating.md#the-update-notice)) |
| Telemetry | `on` | `off` | The anonymous daily ping ([below](#telemetry)) |

A setting that reads `unavailable` can't be changed in this session, and the
page says why, usually because something it needs is missing: checkpoints need
`git` and a project directory, image generation needs a ChatGPT sign-in, and
**Hooks**, **Skills** and **MCP** need something configured. Checkpoints are not
available on native Windows; saving and resuming conversations still works. An
environment variable that sets a row for one run can also make it unavailable to
change.

Settings are stored in `~/.alter-zero/settings.json`. Its top-level keys are
the defaults a new directory starts from, and `projects` holds each
directory's choices. In the file, on and off are `true` and `false`. Edit the
top-level keys by hand to change the defaults:

```json
{
  "hide_thinking": false,
  "projects": {
    "/home/me/work/api": { "hide_thinking": false, "checkpoints": true }
  }
}
```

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
**Spinners:** each moves at its own pace. `tide`, `ripple` and `helix` are
slow; `sparkle`, `gravity` (the default) and `heartbeat` are steady; `comet`,
`whirl` and `bars` are fast. Type `slow`, `steady` or `fast` in `/spinner` to
list one group.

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
settings or your permission rules: `providers.toml` is never read from a
repository. `ALTER_ZERO_PROJECT_CONFIG=0` ignores a project's hooks and MCP
servers for a run.

## Environment variables

A variable applies to the run you start with it and is never saved. Switches
are turned off with `0`, `false`, `no` or `off`. A relative path is read from
the folder the run started in (the `-C` folder, if you gave one), and stays
there when `/worktree` or `/cd` moves the session.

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
| `ALTER_ZERO_API_KEY` | A key tried for any provider that has none of its own |
| `ALTER_ZERO_META_ISSUER` | Local integration tests only. Routes Meta device login and key exchange to an IPv4 loopback server. Leave unset for real accounts. |
| `ALTER_ZERO_CONTEXT_WINDOW` | The model's context window, in tokens, when the provider doesn't report it |
| `ALTER_ZERO_TEMPERATURE` | The sampling temperature |
| `ALTER_ZERO_CLASSIFIER_MODEL` | The model `auto` mode's reviewer uses, from the same provider |
| `ALTER_ZERO_THREAD_TITLE_MODEL` | The model that names the conversation, from the same provider |
| `ALTER_ZERO_PROMPT_SUGGESTION_MODEL` | The model that suggests your next message, from the same provider |
| `ALTER_ZERO_SYSTEM_PROMPT` | A system prompt replacing the built-in one |
| `ALTER_ZERO_CA_FILE` | Extra certificate authorities, as a PEM file |
| `ALTER_ZERO_DUMMY=1` | Run the offline demo |

**Settings for one run**

| Variable | Setting |
| --- | --- |
| `ALTER_ZERO_PERMISSION_MODE` | Permission mode: `manual`, `edit`, `auto` or `master` |
| `ALTER_ZERO_PERMISSIONS=0` | Turns permission checks off entirely |
| `ALTER_ZERO_SHOW_THINKING` | Hide thinking, the other way round: `1` shows the model's reasoning |
| `ALTER_ZERO_VERBOSE` | Verbose output |
| `ALTER_ZERO_TOOLS` | Tools |
| `ALTER_ZERO_CHECKPOINTS` | Checkpoints |
| `ALTER_ZERO_HOOKS`, `ALTER_ZERO_SKILLS`, `ALTER_ZERO_MCP` | Hooks, Skills, MCP |
| `ALTER_ZERO_IMAGEGEN` | Image generation |
| `ALTER_ZERO_TOOL_SEARCH` | Tool search: `auto`, `on` or `off` |
| `ALTER_ZERO_PROJECT_DOC_MAX_BYTES` | The `AGENTS.md` budget; `0` turns Project docs off |
| `ALTER_ZERO_ASK_TIMEOUT_SECS` | Ask timeout, in seconds; `0` waits forever |
| `ALTER_ZERO_TIPS`, `ALTER_ZERO_MASCOT_ANIMATION` | Show tips, Animate mascot |
| `ALTER_ZERO_TERMINAL_TITLE` | Terminal title for this run. Use `1` for thread and project, `thread` for the thread alone or `0` for off |
| `ALTER_ZERO_THREAD_TITLE` | Thread title |
| `ALTER_ZERO_AUTO_RECAP_SECS` | Auto recap, in seconds; `0` is never |
| `ALTER_ZERO_PROMPT_SUGGESTION` | Prompt suggestions |
| `ALTER_ZERO_TELEMETRY=0`, `ALTER_ZERO_UPDATE_CHECK=0` | No telemetry ping and no announcements, no update check |
| `ALTER_ZERO_ANNOUNCEMENTS=0` | No announcements |

**Features and limits**

| Variable | What it does |
| --- | --- |
| `ALTER_ZERO_PROJECT_CONFIG=0` | Ignore the project's hooks and MCP servers |
| `ALTER_ZERO_PLUGINS=0` | Load no plugins |
| `ALTER_ZERO_SCRATCHPAD=0` | No session scratch folder |
| `ALTER_ZERO_HERDR=0` | Skip profile registration, status and terminal titles inside Herdr |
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
| `ALTER_ZERO_SCROLL_MARGINS` | `0` to scroll the whole screen for every new line, for a terminal whose scrollback is missing some; `1` to keep the input box still in Zellij too |

Alter Zero also follows `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and
`NO_PROXY` for its network requests, `SSL_CERT_FILE` for extra certificates,
`DO_NOT_TRACK=1` to turn telemetry off, and `TMPDIR` for temporary files.

## Telemetry

Once a day, Alter Zero sends one anonymous ping so its users can be counted:

- a random install id, the app version and how you installed it
- the operating system (with the Linux distribution) and its version, and the
  CPU architecture
- the terminal, by a name from a fixed list, or `other`
- the cores and the memory, rounded to a power of two
- whether it runs in WSL, a container or over SSH

The collector records the country the request came from, but not the IP
address. Your prompts, files, paths, keys, models and usage are never sent. A
notice explains this before the first ping, and again before a ping that says
more than the notice you saw. Print-mode runs never send one.

The app also asks the collector once a day for announcements, sending nothing
about you. An answer goes only when you give one, without the install id and
with your country and system beside it
([Everyday use](everyday-use.md#answer-the-alter-zero-teams-questions)).

To turn all of it off, set **Telemetry** to `off` in `/settings`, which is kept
for every directory, or set `ALTER_ZERO_TELEMETRY=0` or `DO_NOT_TRACK=1`.
[`TELEMETRY.md`](../../TELEMETRY.md) shows the exact payload, how to check it
yourself, and what the daily update check sends.

## Working inside herdr

In a [herdr](https://herdr.dev) pane, Alter Zero reports whether it is working,
waiting for you, or done, so herdr's sidebar can show it, and a herdr that
restarts reopens the conversation. In a [herdr-core](https://herdr.dev/core)
terminal, the runtime under the Herdr app, it reports the same states, and
what a prompt is waiting on, so `hc` shows Alter Zero by name.

In classic Herdr, add `terminal_title` or `terminal_title_stripped` to
the [agent sidebar](https://github.com/herdrdev/herdr/blob/v0.9.3/docs/next/website/src/content/docs/agents.mdx#L150)
to display the conversation title. The default rows omit it.

Herdr Desktop's Agents list and unnamed tabs use the terminal title,
for example `Fix wrap bug | alter-zero`. The terminal shows up to 48
characters of the thread and 24 of the project. Longer names end in
`…` and the saved conversation title stays intact. Resuming brings back the
[conversation's title](everyday-use.md#the-conversations-title). Herdr
keeps tab names you set yourself. Choose **Terminal title** in `/settings`
to hide the project name or turn off the whole title while keeping
status updates. GNU Screen can misread Unicode as terminal controls, so
Alter Zero skips titles there.

Start Alter Zero once in a **local Herdr Desktop terminal** to add the
Crest SVG and an **Alter Zero** launcher to Herdr's **+** menu. The
launcher looks for `alter-zero` on the target machine's `PATH`. For a
remote session, the icon and launcher live on the computer displaying it.
You can also [add the entry by hand](../cli/herdr.md#installing-the-desktop-profile).

Alter Zero adds a missing entry to `~/.config/herdr-app/programs.json`
and writes `my-icons/alter-zero.svg` in that folder. It checks
`HERDR_APP_HOME` first, then `$XDG_CONFIG_HOME/herdr-app`. The directory
must already exist and use an absolute path. Existing profiles, aliases
and artwork take priority. If you already have a PNG profile, change its
`icon` to `my-icons/alter-zero.svg` and set `tint` to `false`. The next
local session supplies the SVG. To remove the profile, set
`ALTER_ZERO_HERDR=0` to prevent registration, then remove the
`alter-zero` entry and its icon.

## Related

- [Permissions and safety](permissions-and-safety.md): the permission mode,
  rules and the startup review.
- [Skills](using-skills.md), [Subagents](using-subagents.md),
  [Hooks](using-hooks.md) and [MCP servers](using-mcp-servers.md): the files
  under `~/.alter-zero/` and `.alter-zero/` in detail.
- [docs/config/settings.md](../config/settings.md): how settings are built.
