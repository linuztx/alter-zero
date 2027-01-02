# Alter Zero at a glance

The commands, keys, modes, options and files of the release this skill shipped
with. For more than a line about one, read the guide `SKILL.md` names.

## Slash commands

| Command | What it does |
| --- | --- |
| `/clear` | Clear the conversation |
| `/copy` | Copy the last response to the clipboard |
| `/export` | Copy or save the conversation as plain text |
| `/init` | Create an `AGENTS.md` contributor guide for the project |
| `/compact` | Summarize the conversation to free up context |
| `/context` | Show what fills the context window, and the cache hit rate |
| `/usage` | Show the subscriptions' usage limits and when they reset |
| `/archive` | Archive the conversation and start a new one |
| `/resume` | Resume a saved conversation |
| `/recap` | Tell where the work stands and what to do next, in a few sentences. With the user away for five minutes, the app does it by itself (**Auto recap** in `/settings`) |
| `/model` | Search the connected providers' models and switch |
| `/fast`, and any other tier by its name | Answer faster for a higher price, or go back to standard. Listed only for a model that has the tier: some of ChatGPT's and Claude's |
| `/effort` | Choose how much the model thinks |
| `/persistent` | Keep the model working on a long-running task until it is done, waiting between checks. Listed only for a ChatGPT model that has the mode |
| `/fork` | Continue in a copy of the conversation, the original kept |
| `/worktree` | Work in a separate git worktree of the repository |
| `/cd` | Move to another directory and bring the conversation: `/cd <path>`. Alone it goes home, and `/cd -` goes back |
| `/diff` | Review the git changes in a full-screen viewer |
| `/goal` | Show the conversation's goal. `/goal <objective>` sets one and starts on it, and `clear`, `edit`, `pause` or `resume` after it changes it |
| `/login` | Sign in, add an API key, or connect a local model |
| `/logout` | Remove a saved API key or OAuth sign-in |
| `/settings` | Open the settings menu |
| `/theme` | Choose the colour theme |
| `/mascot` | Choose the banner mascot |
| `/spinner` | Choose the status spinner |
| `/hooks` | Browse hooks and trust or stop trusting each one |
| `/skills` | Browse skills and turn each one on or off |
| `/mcp` | Manage MCP servers |
| `/server:prompt` | Run a connected MCP server's prompt. Its arguments follow the name, in order or as `name=value` |
| `/server:skill` | Run a connected MCP server's skill |
| `/plugins` | Browse, install and manage plugins and marketplaces |
| `/donate` | Support the project with a crypto donation |
| `/sponsor` | Sponsor the developer or get in touch |
| `/discord` | Join the community on Discord |
| `/secrets` | Store credentials the agent uses by placeholder without seeing them |
| `/quit` | Exit |

`/<name>` at the start of a message runs the skill of that name. Anywhere in
one, `$<name>` mentions a skill and `@` picks a file or an MCP server's
resource. A line that starts with `!` runs a shell command.

## Keys

| Key | What it does |
| --- | --- |
| Enter | Send; while a turn runs, hand the message to it |
| Tab | Queue the message for after the running turn |
| Alt+↑ | Pull a queued message back to edit |
| Shift+Enter, Ctrl+J, Alt+Enter | Start a new line |
| ↑ / ↓ | Recall earlier input |
| Ctrl+R | Search earlier input |
| Tab in an empty composer | Take the dim message suggested there after a reply. Typing hides it, and **Prompt suggestions** in `/settings` turns it off |
| Esc | Interrupt the running turn |
| Esc Esc | Step back to an earlier message, restoring files when a checkpoint has them |
| Ctrl+O | Open the full transcript |
| Ctrl+D | Show the context sent to the model |
| Ctrl+T | Cycle the thinking level |
| Shift+Tab | Cycle the permission mode |
| Ctrl+B | Move a running command or agent to the background |
| ↓ in an empty composer | Manage background shells, MCP servers' long jobs and agents |
| Ctrl+V | Paste an image |
| ? in an empty composer | List the shortcuts |
| Ctrl+C | Clear the draft; in an empty composer, interrupt a running goal, or quit |

## Permission modes

The footer shows the mode after `⏵⏵`. Shift+Tab steps through them in this
order, and `--permission-mode` sets one for a run.

| Mode | File changes | Shell commands | MCP tool calls |
| --- | --- | --- | --- |
| `manual` | Ask | Ask | Ask |
| `edit` | Run | Ask | Ask |
| `auto`, the default | Run | Read-only ones run; a reviewer model checks the rest | The reviewer checks them |
| `master` | Run | Run | Run |

Reading a file never asks. A command or tool allowed with a "don't ask
again" rule runs without asking in every mode. The agent asks before it loads
an MCP server's skill in every mode but `master`; one the user starts loads
without asking.

## Command line

`az` takes the same arguments where the install script added it.

```text
alter-zero [OPTIONS] [PROMPT]       start, PROMPT as the first message
alter-zero -p [OPTIONS] [PROMPT]    answer once with no screen, then exit
alter-zero mcp <COMMAND>            manage MCP servers from a shell
alter-zero plugin <COMMAND>         install and manage plugins from a shell
alter-zero update                   install the newest release over this one
```

| Option | What it does |
| --- | --- |
| `-c`, `--continue` | Continue the latest conversation in this directory |
| `-r`, `--resume [ID]` | Resume a conversation by id, or pick one from a list |
| `-C`, `--cwd <DIR>` | Run in DIR instead of the current directory |
| `--permission-mode <MODE>` | `manual`, `edit`, `auto` or `master`, for this run |
| `--system-prompt <TEXT>`, `--system-prompt-file <PATH>` | Replace the built-in system prompt for this run |
| `--append-system-prompt <TEXT>`, `--append-system-prompt-file <PATH>` | Add to the system prompt for this run |
| `-p`, `--print` | Answer the prompt, or stdin, with no screen: the answer on stdout |
| `--output-format <FORMAT>` | With `-p`: `text`, `json` or `stream-json` |
| `--max-turns <N>` | With `-p`: stop after N model replies |
| `--verbose` | With `-p`: log each step of the run to stderr |
| `-h`, `--help` | Print help |
| `-V`, `--version` | Print the version |

`alter-zero mcp --help` and `alter-zero plugin --help` list their own commands.
`alter-zero update` is for copies from the install script or an archive.

## Where things live

For each user, in `~/.alter-zero/` (under `%USERPROFILE%` on Windows), or
wherever `ALTER_ZERO_CONFIG_DIR` points:

| Path | What it holds |
| --- | --- |
| `.env` | Keys and sign-in tokens saved by `/login`, unless `ALTER_ZERO_ENV_FILE` names another file: never print it |
| `providers.toml` | Providers the user added |
| `config.json` | The model chosen with `/model`, with its thinking level and speed tier, per directory |
| `settings.json` | `/settings` choices, per directory |
| `permissions.json` | The permission mode and "don't ask again" rules, per directory |
| `skills.json` | Skills turned off with `/skills`, per directory |
| `theme.json`, `mascot.json`, `spinner.json` | Appearance choices |
| `resume.json` | Whether `/resume` shows one line or two per conversation, per directory |
| `trust.json` | Trusted hooks and enabled project MCP servers |
| `secrets.json` | Values stored with `/secrets`: never print it |
| `hooks.json`, `mcp.json` | The user's hooks and MCP servers |
| `mcp-auth.json` | MCP servers' sign-in tokens: never print it |
| `skills/`, `agents/` | Skills and agent definitions, the built-in ones included |
| `plugins.json`, `plugins/` | Marketplaces and installed plugins |
| `sessions/` | Saved conversations |
| `history.jsonl` | Typed input, for ↑ and Ctrl+R |
| `checkpoints/` | File snapshots, in directories with checkpoints on |
| `image-cache/`, `generated_images/` | Pasted and generated images |
| `model-cache/` | Model lists, kept for an hour; safe to delete |
| `telemetry.json`, `update.json`, `tips.json` | The telemetry, update check and tips switches, and their state |

Alter Zero writes no log files. Each session's temporary files go to
`$TMPDIR/alter-zero-<uid>/`, or `/tmp/alter-zero-<uid>/` when `$TMPDIR` is
unset.

In a project:

| Path | What it adds | Runs only once approved |
| --- | --- | --- |
| `AGENTS.md`, `AGENTS.override.md` | Instructions for the agent | No |
| `.alter-zero/skills/`, `.agents/skills/`, `.claude/skills/` | Skills | No |
| `.alter-zero/agents/` | Agent definitions | No |
| `.alter-zero/hooks.json`, at the root | Hooks | Yes, in the startup review |
| `.alter-zero/mcp.json` or `.mcp.json`, at the root | MCP servers | Yes, in the startup review |
| `.agents/plugins/marketplace.json` | A plugin marketplace, listed in `/plugins` | Plugins install only when chosen |

## Environment variables

Each applies to the run it is set for and is never saved;
`docs/guides/configuration.md` lists them all.

| Variable | What it does |
| --- | --- |
| `ALTER_ZERO_PROVIDER`, `ALTER_ZERO_MODEL` | Choose the provider and model before launch |
| `LLAMACPP_HOST`, `LLAMACPP_API_KEY` | The address of a [llama.cpp](https://llama.app) `llama-server`, and its key if it was started with one, for provider `llamacpp`. `/login` → **Sign in with a local model** tests and saves both. The default is `127.0.0.1:9931`; builds from before October 2026 listen on 8080 |
| `META_API_KEY` | The key for provider `meta`. A Muse subscription is `meta_muse`, signed in to with `/login` |
| `ALTER_ZERO_CONFIG_DIR` | Use another configuration folder |
| `ALTER_ZERO_PERMISSION_MODE` | The permission mode for the run |
| `ALTER_ZERO_SYSTEM_PROMPT` | Replace the built-in system prompt |
| `ALTER_ZERO_SKILLS=0` | Run without skills |
| `ALTER_ZERO_TELEMETRY=0`, `DO_NOT_TRACK=1` | Send no telemetry ping |
| `ALTER_ZERO_UPDATE_CHECK=0` | Skip the update check |
| `ALTER_ZERO_THREAD_TITLE=0` | Don't name conversations |
| `ALTER_ZERO_PROMPT_SUGGESTION=0` | Don't suggest the next message |
| `ALTER_ZERO_TERMINAL_TITLE` | The terminal's title: `1` for thread and project, `thread` for the thread alone, `0` to leave it alone |
| `ALTER_ZERO_AUTO_RECAP_SECS` | How many seconds the user is away before a recap nobody asked for; `0` is never. **Auto recap** in `/settings` takes `5m`, `10m`, `30m`, `1h` or `never`, and `/recap` works either way. Away is the terminal out of focus, or nothing typed where it doesn't report that, as in tmux without `set -g focus-events on` |
| `ALTER_ZERO_HERDR=0` | Register no launcher and send no titles or status in Herdr |
| `ALTER_ZERO_IMAGE_PROTOCOL` | Force `kitty`, `iterm2`, `sixel` or `halfblocks` pictures |
| `ALTER_ZERO_CA_FILE` | Trust extra certificate authorities, from a PEM file |
| `ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT=1` | Stop asking the terminal to report Shift+Enter, when keys misbehave |
| `HTTPS_PROXY`, `NO_PROXY` | Reach the network through a proxy |
