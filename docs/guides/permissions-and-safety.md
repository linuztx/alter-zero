# Permissions and safety

Alter Zero runs real commands and edits real files, so you decide how much it
may do on its own. This page covers the four permission modes and the reviewer
behind the default one, answering an approval prompt, the rules it remembers,
what has to be trusted before it runs, handing the agent credentials it never
sees, and undoing file changes with checkpoints.

## Choose a permission mode

The mode is the last word in the footer, after `⏵⏵` (`⏵⏵ auto`).
**Shift+Tab** steps through the four modes in this order: `manual` → `edit`
→ `auto` → `master`.

| Mode | File changes | Shell commands | MCP tool calls |
| --- | --- | --- | --- |
| `manual` | Ask | Ask | Ask |
| `edit` | Run | Ask | Ask |
| `auto` (the default) | Run | Read-only ones run; the reviewer checks the rest | The reviewer checks them |
| `master` | Run | Run | Run |

A command or tool you've allowed with a rule runs without asking in every
mode, and so does keyboard input the agent types into an interactive program
it started, once you've allowed that program. Reading a file never asks, and
neither do the agent's tools for its task list, its questions to you, your own
skills, and starting subagents, whose own calls are checked like any other.

**An MCP server's skill always asks**, except in `master`: a skill is a set of
instructions, and these are somebody else's. So the agent asks before it loads one,
in `auto` as well, and before it reads something from one server because of
another's skill ([MCP servers](using-mcp-servers.md#use-a-servers-skills)). A skill
you start yourself, with `/server:skill`, is loaded without asking.

Each switch confirms itself, for example
`Mode: edit — file edits run without asking, commands still ask`. `/settings`
has the same switch as **Permission mode**.

The mode is remembered for each directory, so a project you keep in `manual`
stays there. To use a mode for one run without saving it, start with
`--permission-mode manual`, or set `ALTER_ZERO_PERMISSION_MODE=manual`.

Two things to know before you relax the mode:

- **File changes aren't limited to the project.** In `edit`, `auto` and
  `master`, a file change runs without asking wherever the file is, including
  your home directory. Only `manual` asks about every write. If that matters,
  run the agent in `manual`, or inside a container or virtual machine.
- **`master` asks nothing at all.** The footer turns red, and there is no
  confirmation. Keep it for disposable environments.

## How the reviewer in `auto` mode works

In `auto` mode, every shell command that could change something, every MCP
tool call, and every keystroke the agent types into an interactive program is
first checked by a reviewer: a short request to the same model you're using,
with no tools. Commands that provably only read, such as `ls`, `cat`, `grep`,
`git status`, `git diff` and `find` without `-delete` or `-exec`, skip the
review on Unix. PowerShell commands on Windows do not use Bash's read-only
shortcut or saved Bash rules. A remembered PowerShell approval applies only
to that exact script. File changes are never reviewed: in `auto` they simply
run.

The reviewer lets through ordinary project work: reading and searching, `git`
in the project, building, testing, linting and formatting, running the
project's own code and scripts, creating, changing or deleting files inside
the working directory and the agent's scratchpad, and installing dependencies
with the project's package manager. For MCP tools, it lets through calls that
look things up.

These run only if you asked for them:

- `sudo`, `su` and system administration
- destroying things outside the working directory, such as a broad `rm -rf`,
  `mkfs`, `dd`, or a force-push that rewrites shared history
- piping a download into a shell (`curl … | sh`)
- anything that would persist, such as editing shell profiles, cron jobs,
  autostart entries or services
- reading credentials (`~/.ssh`, `~/.aws`, an unrelated `.env`)
- killing unrelated processes, shutting down, and obfuscated commands
- MCP calls that destroy remote data, post or send as you, or spend money

**To ask, say it.** Name the command, the script, the target or the result:
"run scripts/deploy.sh", "install nginx with apt", "force-push this branch".
You can also allow a kind of action from now on ("you can use sudo for apt"),
or just answer "yes" when the agent asks. Only your own messages count, never
the agent's account of them. These don't count as asking:

- a goal the action might serve ("clean up the repo") or a question ("can we
  fix that?")
- permission for everything at once ("do whatever you need"): that's what
  `master` is for
- text you pasted, such as a README, unless you tell the agent to follow it
- what a project's own skill says. Starting one of **your** skills with its
  `/name` asks for what it says; one that came with a repository can't approve
  anything
- "run deploy.sh" said before a `/cd` or `/worktree`, when it's the new
  directory's `deploy.sh` that would run

A limit you set, such as "don't push until I've reviewed it", holds until you
lift it.

**A step can wait for another.** "Publish it once the tests pass" lets the
publish through after a test run that went well, and not after one that failed
or is still going. The reviewer sees the exit code each command ended with and
never what it printed, so a step that waits for some text takes more:

- With "once check.sh says ready", a plain `./check.sh` is not enough. The agent
  has to run a command that tests for the word, such as
  `./check.sh | grep -q ready`. It is told so when it is blocked, and can go on
  without you.
- What no exit code can show, such as what a subagent thought of the release, is
  yours to confirm. The agent asks you, and your "yes" lets it through. A "yes"
  you gave before, to doing it once it is ready, doesn't.
- A test run piped into another command, such as `npm test | tail`, ends the way
  the last command does, so it doesn't count.

For a step you want to decide yourself, say "ask me first".

**A few things are refused whoever asks:** wiping your home directory or the
system, sending credentials or private data somewhere you didn't name for it,
loosening Alter Zero's own permission checks, and attacking systems that
aren't yours. If you really mean one of these, run it yourself with `!`.

**A script is judged by what it does.** When a command runs one, the reviewer
reads it, so a harmless name doesn't hide what a script the agent wrote would
do. One you told the agent to run may do what it's for, such as the `sudo` in a
deploy. A surprise in it, such as a test script that edits your shell profile,
is blocked until you say yes to it. Outside the project and the agent's
scratchpad it reads only what is clearly a script, by its ending or its `#!`
line, so a private key is never taken for one.

A refused call doesn't run: its cell turns red with `Denied by auto mode
classifier` and the reason, and the agent is told to work another way, or to
stop and say what it needs and why. If you do want it, reply that it should go
ahead. The third refusal in a row is put to you instead: the ordinary prompt
opens, headed `Auto mode's safety check has blocked 3 actions in a row.` You
can also switch modes with **Shift+Tab**, or run the command yourself with
`!`.

If the review itself fails, for example because the model is unreachable, you
get the ordinary prompt too, headed `Auto mode's safety check failed:` and
the reason.

What this costs: one extra request to your model for each reviewed call,
usually taking a few seconds. GitHub Copilot counts these as the agent's own
work, not as premium requests. The request goes to the provider you're already
using and carries the command with any script it runs, your recent messages
and the agent's recent actions with how each ended, but no tool output. An
`.env` file is never sent, and the values of your
[stored secrets](#give-the-agent-credentials-it-never-sees) are left out. To
review with a different model from the same provider, set
`ALTER_ZERO_CLASSIFIER_MODEL` to its id. The reviewer is only as good as the
model behind it: small models are easier to fool, so prefer a capable one for
`auto`. **Ctrl+D** then **Tab** shows what the reviewer reads.

## Answer an approval prompt

When a call needs your approval, a prompt takes the composer's place. It shows
the whole new file or the diff for a file change, and the command with the
agent's description of it for a shell command:

```text
 Create file
 hello.py
 ╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌
 1 #!/usr/bin/env python3
 2
 3 def main():
 4     name = input("What's your name? ")
 5     print(f"Hello, {name}! Welcome to Python.")
 ╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌
 Do you want to create hello.py?
 ❯ 1. Yes
   2. Yes, allow all edits during this session (shift+tab)
   3. No
 Esc to cancel · Tab to amend
```

| Key | What happens |
| --- | --- |
| **Enter** or **1** | Run it this once |
| **2** | Run it and remember the answer (see below) |
| **3** | Refuse. The agent is told to stop and wait for you |
| **Tab** | Refuse with a note: type what to do instead and press **Enter**. The agent reads your note |
| **Ctrl+E** | On a command, refuse for now and have the agent explain what the command does |
| **Esc** | Refuse and stop the turn |

What option **2** remembers depends on the call:

| Call | Option 2 says | What it does |
| --- | --- | --- |
| File change | `Yes, allow all edits during this session (shift+tab)` | Switches to `edit` mode, which is saved for this directory like any mode change |
| Shell command | `Yes, and don't ask again for: npm test *` | Saves a rule for this directory |
| MCP tool | `Yes, and don't ask again for <Server> - <tool> commands in <directory>` | Saves a rule for that one tool in this directory |
| Input to an interactive program | `Yes, and don't ask again for this session` | Remembered until you quit |
| An MCP server's skill | `Yes, and don't ask again until its files change` | Saved for this directory, for the skill as it is now |

A prompt with nothing to remember has only `Yes` and `No`, numbered 1 and 2. That
is the case when one of your [hooks](using-hooks.md) wants to be asked about a tool
that never asks by itself.

If several calls need approval at once, the prompts queue and come one after
another. Whatever you had typed in the composer is kept and comes back when
the prompts close. **Ctrl+O** and **Ctrl+D** still work while a prompt is open,
if you want to look around before deciding.

## Rules: what "don't ask again" saves

A command rule covers the program, plus the subcommand for tools that have
them:

| You approved | Rule saved | Also covers |
| --- | --- | --- |
| `python3 scripts/build.py` | `python3 *` | Any `python3` command |
| `git status --short` | `git status *` | `git status` with any arguments, but not `git push` |
| `npm run build` | `npm run *` | Any `npm run` script |
| `make test 2>&1 \| tee out.log` | That exact command | Only the same command, character for character |

A command with redirects, `$(…)`, backticks, a wrapper such as `sudo`, `env`
or `xargs`, or a leading `VAR=value` is only ever saved as the exact command.
In a pipeline or a `&&` chain, every part has to be allowed before the whole
runs without asking.

Rules and the mode are saved per directory in `~/.alter-zero/permissions.json`:

```json
{
  "projects": {
    "/home/me/app": {
      "allow_commands": ["git status *", "python3 *"],
      "mode": "edit"
    }
  }
}
```

The skills of MCP servers you allowed for good are there too, under
`allow_mcp_skills`.

There's no list of rules inside the app. To remove one, quit Alter Zero and
delete it from the file. Keep the file valid JSON: a file that doesn't parse is
treated as empty, and the next rule you save rewrites it, losing every other
directory's rules.

## Nothing runs on its own unseen

Hooks run commands whenever their event fires, and MCP servers start
programs or connect to URLs. At startup, Alter Zero asks you to review
new or changed items from these sources.

- hooks from your `~/.alter-zero/hooks.json`, from the project's
  `.alter-zero/hooks.json`, and from enabled plugins
- MCP servers from the project's `.alter-zero/mcp.json` or `.mcp.json`, and
  from enabled plugins

Each item shows exactly what it would run: a hook's whole command, or a
server's command line or URL with the names of its environment variables and
headers. A changed item shows what it was before.

| Key | What it does |
| --- | --- |
| **Space** | Select or deselect an item. At startup, everything starts selected |
| **Enter** | Trust the selected hooks, or enable the selected servers |
| **Esc** | Continue without trusting any hook, or with every server disabled |
| **Ctrl+C** | At startup, quit without answering. During a session, close the review |

A hook you don't trust doesn't run, and you're asked about it again at the next
launch. A server you don't enable stays disabled until you turn it on in
`/mcp`. An enabled server's tool calls still follow your permission mode.

Trust is pinned to the hook's exact command: editing the command in
`hooks.json` asks again. It does not cover the files that command runs, so a
trusted `./scripts/format.sh` stays trusted when `format.sh` changes. Review
what the scripts in a project do before trusting hooks that call them.

Change your mind later in `/hooks`, where **Enter** on a hook trusts it or
stops trusting it, and in `/mcp`. Decisions are kept in
`~/.alter-zero/trust.json`, outside the project, so a repository can't
pre-approve itself.

Personal servers already in `~/.alter-zero/mcp.json` at launch start
without review unless disabled. During a session, the agent can edit
that file. Opening `/mcp` or sending another message
[asks before starting new or changed entries](using-mcp-servers.md#use-a-new-server-in-the-same-session).
This review starts with every box clear. Press **Space** to select the
servers you trust, then **Enter** to enable them. A second **Enter** after
sending a message can't approve a server.

Skills and agent definitions need no review.

## Give the agent credentials it never sees

`/secrets` stores credentials that the agent can use by name without the value
ever reaching the model, the screen or the saved conversation.

1. Run `/secrets` and press **n** (or choose `+ Add a secret`).
2. Enter a **Name**, such as `DB_PASSWORD`, then the **Value**, and optionally a
   **Context** that tells the agent what it's for. Press **Enter** to save.
3. Ask the agent to use it. It writes the placeholder `<secret:DB_PASSWORD>`
   in a command, a file or an MCP call, and the real value is put in only at
   the moment the tool runs.

The page lists your secrets by name. The highlighted one shows its placeholder
and its context, and never its value. **Enter** edits it: leave the value empty
to keep the one you stored. **c** copies the placeholder, to paste into a
message. **d** asks, then deletes it on a second **d**; **Esc** keeps it.

Wherever the exact value turns up in output, the placeholder is shown instead.
If you type or paste a stored value into a message, it's swapped for its
placeholder before the agent sees it, and a note says
`Hid the value of <secret:DB_PASSWORD> from the agent`. A command naming a
secret that doesn't exist is refused before it runs.

The limits:

- Only the exact text is hidden. If a command prints the value encoded, such as
  in base64, it shows through.
- A value you sent before storing it as a secret stays in that earlier message.
- Values are kept in `~/.alter-zero/secrets.json`, readable only by your user
  account but not encrypted. They're shared by every directory.

[docs/slash-commands/secrets.md](../slash-commands/secrets.md) covers the
details.

## Undo file changes with checkpoints

Rewinding with **Esc Esc** takes back messages, but not the files the agent
changed. Checkpoints add that: a snapshot of the working directory at the start
of the session and after every turn, so a rewind restores your files too.

**Turn them on** with **Checkpoints** in `/settings` for the current directory,
then restart Alter Zero there so the first snapshot is taken. For a single run,
start with `ALTER_ZERO_CHECKPOINTS=1` instead.

**What they need:** `git` installed, and a project directory. They're refused
for your home directory, a filesystem root, system directories, and shared
folders such as `/tmp` itself (a project inside `/tmp` is fine). A directory of
more than 20,000 files or 256 MiB turns them off at startup with a message
saying so; raise the limits with `ALTER_ZERO_CHECKPOINT_MAX_FILES` and
`ALTER_ZERO_CHECKPOINT_MAX_BYTES` (`0` means no limit).

**What's saved:** everything in the working directory except files your
`.gitignore` excludes and common generated folders: `.git`, `node_modules`,
`target`, `.venv`, `venv`, `__pycache__` and a few caches. Snapshots go to a
separate store under `~/.alter-zero/checkpoints/`. Your own Git repository,
its index and branches are never touched.

**Restoring:**

- **Esc Esc**, then **Enter** on a message, puts the files back the way they
  were when you sent that message: `Reset files to the checkpoint for that
  message`. The conversation comes back at once and the message says when the
  files are done. Anything you send before that waits for them.
- `/resume`, `--continue` and `--resume` put back the files as the resumed
  session left them: `Restored files to this session's checkpoint`.

A restore asks for no confirmation. It resets the whole working directory,
including edits you made yourself since that point. The state just before the
restore is saved in the store, but you can only get it back with Git commands.

**Disk space:** snapshots are never pruned. To reclaim the space, delete the
directory's folder under `~/.alter-zero/checkpoints/`. Doing that drops every
snapshot for that project.

## Headless runs

With `alter-zero -p` nobody is there to answer, so a call that would ask is
refused instead, and the run lists it in its result. Rules you saved in the
app still apply. See [Scripting and CI](scripting-and-ci.md#permissions-in-headless-runs).

## Turning the gate off

`ALTER_ZERO_PERMISSIONS=0` starts a run with no permission checks at all:
every call runs and the footer shows no mode. Only use it where nothing can be
harmed, such as a throwaway container.

## Related

- [Quickstart](quickstart.md#5-choose-what-needs-your-approval): approvals in a
  first session.
- [Hooks](using-hooks.md): allow, block or change tool calls with your own
  commands, which also run in `master`.
- [docs/tools/permissions.md](../tools/permissions.md): how the gate, the
  rules and the reviewer are built.
