# Alter Zero at a glance

The commands, keys, modes, options and files of the release this skill
shipped with. For more than a line about one of them, read the guide
`SKILL.md` points to; `docs/guides/commands-and-keys.md` lists every key by
context.

## Slash commands

`/` in the composer lists them, and typing filters the list.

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
| `/agents` | Switch chats and agents without restoring files, or join a live chat in another terminal |
| `/model` | Switch the model |
| `/fast`, and any other tier by its name | Switch the model's speed tier, listed only for a model that has tiers |
| `/effort` | Choose how much the model thinks |
| `/fork` | Continue in a copy of the conversation, the original kept |
| `/worktree` | Work in a separate git worktree of the repository |
| `/diff` | Review the git changes in a full-screen viewer |
| `/login` | Sign in, add an API key, or connect a local model |
| `/settings` | Open the settings menu |
| `/theme` | Choose the colour theme |
| `/mascot` | Choose the banner mascot |
| `/spinner` | Choose the status spinner |
| `/hooks` | Browse hooks and trust or stop trusting each one |
| `/skills` | Browse skills and turn each one on or off |
| `/mcp` | Manage MCP servers |
| `/plugins` | Browse, install and manage plugins and marketplaces |
| `/donate` | Support the project with a crypto donation |
| `/sponsor` | Sponsor the developer or get in touch |
| `/discord` | Join the community on Discord |
| `/secrets` | Store credentials the agent uses by placeholder without seeing them |
| `/quit` | Exit |

In a message, `$name` asks for a skill by name and `@` picks a file; a line
that starts with `!` runs a shell command.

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
| Esc Esc | Step back to an earlier message; restore files if checkpointed and no other chat in this process is working |
| Ctrl+O | Open the full transcript |
| Ctrl+D | Show the context sent to the model; Tab switches to the classifier |
| Ctrl+T | Cycle the thinking level |
| Shift+Tab | Cycle the permission mode |
| Ctrl+B | Move a running command or agent to the background |
| ← in an empty composer | Open the agent command center, even mid-turn. Tab filters, / searches, Enter opens, n starts a new chat, ? lists keys |
| ↓ in an empty composer | Manage background shells and agents |
| Ctrl+V | Paste an image |
| ? in an empty composer | List the shortcuts |
| Ctrl+C | Clear the draft; on an empty composer, quit |

On the same Linux or macOS machine, use the same OS account and sessions
folder. Open `/agents` and press **Enter** on another terminal's **Live chat**.
The ordinary chat opens in place. Both terminals share one composer,
**including unsent drafts and answers**. Either can send, steer or approve.
Both can change the project's permission mode or remember rules. Detaching
doesn't undo those changes. New chats use the run's explicit mode or the
latest saved mode for the directory. Existing chats keep their live mode.
**Esc** interrupts a running turn and **Ctrl+T** cycles thinking. **Ctrl+O**
opens the transcript; **Ctrl+D** shows the same chat's context and **Tab**
switches to the classifier. Each terminal scrolls independently and draws
pictures from the original files. Only the original runs the agent
in its checkout and saves the chat. **←** on an empty composer or `/agents`
returns to your own selection. In a draft, ← moves the cursor. **Ctrl+G**
detaches locally even in a prompt or if the writer stops responding. If
the original exits or disconnects, you're back at the list too. A delayed
Enter won't submit a changed draft. After **Text not sent**, **Ctrl+Y**
restores unsent text without sending it. Paste up to 1 MiB at a time.
After a refusal, change the active field before Enter or Tab. Moving the
cursor or cancelling Ctrl+R leaves the draft protected. Edit the draft,
paste a smaller piece or accept a history match to replace it.

Use slash commands and menus like `/model`, `/settings`, `/theme` and
`/context` from either keyboard. `/clear` starts a fresh chat for everyone
without disconnecting the terminals. The previous chat stays saved. Run
`/login`, `/secrets`, `/mcp`, `/worktree`, `/diff`, `/resume`, `/fork` and
`/archive` in the original terminal. Either keyboard can browse `/hooks`
and `/plugins`, and switch installed plugins on or off for this project.
Only the original can change hook trust, install, update or uninstall
plugins, or add, update or remove marketplaces. Plugin changes, saved
project MCP decisions and hook revocations reach the other chats in that
instance, even while parked. Review a managed plugin's hooks and servers
again after an update. A delayed review stays with the chat that made the
change, not a second chat repeating it. New entries wait for a later
page. **Cleanup incomplete** names leftover files, not a failed update.
Open chats retry temporary package, lock and registry read failures.
After restoring access, retry a failed chat open in `/agents`.
Before downgrading, check managed `root`
paths in `plugins.json` as described in `docs/guides/updating.md`.
Use a separate `ALTER_ZERO_PLUGINS_DIR` if they are missing or stale.
If a server changes during review, approve its new definition separately.
In `/mcp`, choose **Review** on a pending server. A tool approval doesn't
follow a replacement server. Disabling one stops queued tool calls, tool
retries and pending sign-ins. It can't recall requests already sent.
`/quit` from a joined terminal leaves the chat without quitting the original.

If the writer is too old or incompatible, `/agents` follows saved updates
read-only instead. ↑/↓ scroll, End follows, ← or Esc returns, `r` retries,
`f` forks and `n` starts fresh. Retrying while it's still open keeps your
place without a notice.
`/resume`, `--resume` and `--continue` don't join: a held chat gets the
open-elsewhere notice, or an error with `-p`.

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
commands. `alter-zero update` updates a Linux or macOS install made by the
script or from an archive; every other install updates the way it was made
(`docs/guides/updating.md`).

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
