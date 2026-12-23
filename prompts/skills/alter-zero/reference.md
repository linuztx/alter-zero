# Alter Zero at a glance

The commands, keys, modes, options and files of the release this skill
shipped with. For more than a line about one of them, read the guide
`SKILL.md` points to; `docs/guides/commands-and-keys.md` lists every key by
context.

## Slash commands

`/` in the composer lists them, then the skills, and typing filters the list.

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
| `/model` | Search by model or provider (hyphens or underscores), preview capabilities and switch models |
| `/fast`, and any other tier by its name | Switch the model's speed tier, listed only for a model that has tiers |
| `/effort` | Choose how much the model thinks |
| `/fork` | Continue in a copy of the conversation, the original kept |
| `/worktree` | Work in a separate git worktree of the repository |
| `/diff` | Review the git changes in a full-screen viewer |
| `/goal` | Show the saved conversation goal. `/goal <objective>` sends the objective and its active status together. Ctrl+D shows the message sent to the model. Type a space after `/goal` for `clear`, `edit`, `pause` and `resume`. Tab completes and Enter submits the literal text. Ctrl+O shows the original objective under **Goal set** and each later change |
| `/login` | Sign in, add an API key, or connect a local model |
| `/logout` | Remove a saved API key or OAuth sign-in |
| `/settings` | Open the settings menu |
| `/theme` | Choose the colour theme |
| `/mascot` | Choose the banner mascot |
| `/spinner` | Choose the status spinner |
| `/hooks` | Browse hooks and trust or stop trusting each one |
| `/skills` | Browse skills and turn each one on or off |
| `/mcp` | Manage MCP servers |
| `/server:prompt` | Run a prompt a connected MCP server offers, listed last as `/server:prompt (MCP)`. Arguments follow the name. The last takes the rest of the line, an earlier one with spaces needs quotes, and `name=value` sets one by name. The server's text goes to the model with the command; Ctrl+O shows it |
| `/plugins` | Browse, install and manage plugins and marketplaces |
| `/donate` | Support the project with a crypto donation |
| `/sponsor` | Sponsor the developer or get in touch |
| `/discord` | Join the community on Discord |
| `/secrets` | Store credentials the agent uses by placeholder without seeing them |
| `/quit` | Exit |

A message that opens with `/<name>` runs the skill of that name, and the words
after it say what to do with it. A built-in command keeps its name over a
skill's, and a skill over an MCP prompt's. Anywhere in a message, `$<name>`
mentions a skill and `@` picks a file; a line that starts with `!` runs a shell
command.

## Keys

| Key | What it does |
| --- | --- |
| Enter | Send; while a turn runs, hand the message to it |
| Tab | Queue the message for after the running turn |
| Alt+↑ | Pull a queued message back to edit |
| Shift+Enter, Ctrl+J, Alt+Enter | Start a new line |
| ↑ / ↓ | Recall earlier input |
| Ctrl+R | Search earlier input |
| Esc | Interrupt the running turn |
| Esc Esc | Step back to an earlier message, restoring files when a checkpoint has them |
| Ctrl+O | Open the full transcript |
| Ctrl+D | Show the context sent to the model |
| Ctrl+T | Cycle the thinking level |
| Shift+Tab | Cycle the permission mode |
| Ctrl+B | Move a running command or agent to the background |
| ↓ in an empty composer | Manage background shells and agents |
| Ctrl+V | Paste an image |
| ? in an empty composer | List the shortcuts |
| Ctrl+C | Clear the draft. With an empty composer, interrupt a running goal or otherwise quit |

## Permission modes

The last word in the footer, after `⏵⏵` (`⏵⏵ auto`). Shift+Tab steps through
them in this order, and `--permission-mode` sets one for a single run.

| Mode | File changes | Shell commands | MCP tool calls |
| --- | --- | --- | --- |
| `manual` | Ask | Ask | Ask |
| `edit` | Run | Ask | Ask |
| `auto`, the default | Run | Read-only ones run; a reviewer model checks the rest | The reviewer checks them |
| `master` | Run | Run | Run |

Reading a file never asks. A command or tool allowed with a "don't ask
again" rule runs without asking in every mode.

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

`alter-zero mcp --help` and `alter-zero plugin --help` list their own
commands.

## Updating

Where the binary is says how it was installed, and so how it updates
(`docs/guides/updating.md`):

| Binary in | Installed with | Update with |
| --- | --- | --- |
| `~/.local/bin` | the install script | `alter-zero update` |
| npm's global `bin` | npm, pnpm, Yarn or Bun | that package manager |
| `/usr/bin` | the AUR package | the AUR helper |
| `~/.cargo/bin` | `cargo install --path .` in a clone | `git pull`, then the same command |
| `%LOCALAPPDATA%\AlterZero\bin` | the Windows installer | `alter-zero update` or `az update` |
| a `target/` folder | a build in a clone | `git pull` and a rebuild |

A Windows build that says self-update is unavailable needs one manual
upgrade.

## Terminal title

Terminal title in `/settings` controls the tab or window title. Set
`ALTER_ZERO_TERMINAL_TITLE=1` for thread and project (default), `thread`
for the thread alone or `0` to leave the terminal title alone.
The terminal shows up to 48 characters of the thread and 24 of the project.
`ALTER_ZERO_THREAD_TITLE=0` stops naming conversations. The default terminal
title then shows only the project.

Herdr Desktop uses the terminal title alongside the agent's status. A local
Desktop session adds the launcher, name and Crest SVG to its existing
configuration. Classic Herdr panes can show the title in the optional
`terminal_title` or `terminal_title_stripped` sidebar fields.
`ALTER_ZERO_HERDR=0` disables registration, titles and status reporting
in Herdr (`docs/guides/configuration.md`).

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

## What it sends

What the user types goes to the model provider they connected, and to
whatever the tools send it to. Alter Zero itself sends one anonymous ping a
day (a random install id, the version, the OS and its version, the CPU
architecture) and asks GitHub once a day for the newest release. The collector
keeps the country a ping came from, never the IP address, and no prompt, code,
path, key or model is ever sent. `/settings` or a variable below turns either
off. `TELEMETRY.md` is the whole statement.

## Donations

`/donate` shows these addresses, and Enter there copies one whole, which is
the safer way.

| Coin | Networks | Address |
| --- | --- | --- |
| BTC, Bitcoin | Bitcoin (Native SegWit) | `bc1qhwamfrwuhz64pk00l75ykfff2ang22ns64chf7` |
| ETH, Ethereum | Ethereum, Linea, Base, Arbitrum, BNB Chain, OP, Polygon | `0xEAf6fbabB9DBE7a23BfE22A7A6c4aCe02063524b` |
| SOL, Solana | Solana | `Gwhv5c6uAa6aAz1MjwzV9QJpbm7CJWy2kuCeZ75mFc94` |

## Environment variables

Each applies to the run it is set for and is never saved;
`docs/guides/configuration.md` lists them all.

| Variable | What it does |
| --- | --- |
| `ALTER_ZERO_PROVIDER`, `ALTER_ZERO_MODEL` | Choose the provider and model before launch |
| `META_API_KEY` | Use a [Meta Model API key](https://dev.meta.ai/api-keys) with provider `meta`. For a Muse subscription, choose Meta Muse under account sign-in in `/login` and use `meta_muse` instead |
| `ALTER_ZERO_CONFIG_DIR` | Use another configuration folder |
| `ALTER_ZERO_PERMISSION_MODE` | The permission mode for the run |
| `ALTER_ZERO_SYSTEM_PROMPT` | Replace the built-in system prompt |
| `ALTER_ZERO_SKILLS=0` | Run without skills |
| `ALTER_ZERO_TELEMETRY=0`, `DO_NOT_TRACK=1` | Send no telemetry ping |
| `ALTER_ZERO_UPDATE_CHECK=0` | Skip the update check |
| `ALTER_ZERO_IMAGE_PROTOCOL` | Force `kitty`, `iterm2`, `sixel` or `halfblocks` pictures |
| `ALTER_ZERO_CA_FILE` | Trust extra certificate authorities, from a PEM file |
| `ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT=1` | Stop asking the terminal to report Shift+Enter, when keys misbehave |
| `HTTPS_PROXY`, `NO_PROXY` | Reach the network through a proxy |
