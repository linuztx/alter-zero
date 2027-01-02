# Alter Zero guides

How to install Alter Zero, connect it to a model and put it to work. These
guides are written for people using the app. The rest of `docs/` holds the
design notes behind it, written for contributors; [docs/README.md](../README.md)
maps them.

The guides write the command as `az`, the short name the
[install scripts](installation.md#the-az-command) add beside `alter-zero`.
The two names start the same program. With npm, from the AUR, from source or
from a ZIP you unpack yourself you have `alter-zero` alone, and the scripts
leave `az` to a program that already has it, such as the Azure CLI; either
way, type `alter-zero` where a guide says `az`. Scripts and CI jobs use
`alter-zero`, which every install has.

## New to Alter Zero

Read these four in order:

1. [Install Alter Zero](installation.md): the install script, npm, the AUR, a
   container, or a build from source.
2. [Quickstart](quickstart.md): your first session, from the offline demo to a
   finished task.
3. [Connect a model](connecting-models.md): sign in to a subscription, add an
   API key or connect a local model.
4. [Everyday use](everyday-use.md): the composer, steering a running turn,
   files, shell commands, images and background work.

## Get started

| Guide | What it helps you do |
| --- | --- |
| [Install Alter Zero](installation.md) | Install on Linux, macOS or Windows, check the install, uninstall |
| [Update Alter Zero](updating.md) | Keep the app current, pin a version, see what changed |
| [Quickstart](quickstart.md) | Go from a fresh install to a first finished task |
| [Connect a model](connecting-models.md) | Sign in to a provider, run a local model, add your own provider, pick a model and its thinking effort |
| [Configure Alter Zero](configuration.md) | Change settings and appearance, give the agent project instructions, find every file and environment variable |

## Work with the agent

| Guide | What it helps you do |
| --- | --- |
| [Everyday use](everyday-use.md) | Write and steer requests, point at files, run shell commands, paste images, manage background work, catch up after a break, review changes, answer the Alter Zero team's questions |
| [Permissions and safety](permissions-and-safety.md) | Choose what runs without asking, answer approval prompts, keep checkpoints, hand the agent credentials it never sees |
| [Sessions: save, resume, rewind](saving-and-resuming.md) | Pick up a conversation later, rewind to an earlier message, keep a long conversation within the context window |
| [Scripting and CI](scripting-and-ci.md) | Run one prompt with no screen from a script, a cron job or a CI step |

## Extend the agent

| Guide | What it helps you do |
| --- | --- |
| [Skills](using-skills.md) | Use the built-in skills and write your own `SKILL.md` |
| [Subagents](using-subagents.md) | Delegate focused work to agents with their own context, and define your own |
| [Hooks](using-hooks.md) | Run your own commands around tool calls and turns to approve, block or add context |
| [MCP servers](using-mcp-servers.md) | Connect tools over stdio, HTTP or SSE, including servers that sign in with OAuth, and run their prompts as slash commands |
| [Plugins](using-plugins.md) | Install skills, agents, hooks and MCP servers from a marketplace |

## Reference

| Guide | What it helps you do |
| --- | --- |
| [Commands and keys](commands-and-keys.md) | Look up every slash command, every key by context and every command-line option |
| [Troubleshooting](troubleshooting.md) | Fix common problems with installing, signing in, the terminal, images and the clipboard |

## Getting help

- Inside the app, `/` lists every command and `?` in an empty composer lists
  the shortcuts.
- Ask the agent about Alter Zero itself: the built-in `alter-zero` skill
  answers from these guides, for the version you run, and drafts a bug
  report as a link that opens GitHub's form filled in, for you to check and
  submit.
- Ask the community on [Discord](https://discord.gg/EDBSpmq2fV) (`/discord`
  shows the invite in the app).
- Report a bug as a [GitHub issue](https://github.com/linuztx/alter-zero/issues)
  with your terminal, your OS, the output of `az --version` and the steps
  that reproduce it.
- [CHANGELOG.md](../../CHANGELOG.md) records what changed in each release.
