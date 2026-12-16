# Sessions: save, resume, rewind

Every conversation is saved as you go, so you can close the terminal and pick
up where you stopped. This page covers resuming, rewinding to an earlier
message, forking, starting fresh, and keeping a long conversation within the
model's context window.

## Every conversation is saved

A conversation is written to disk from its first message, under
`~/.alter-zero/sessions/`, one file per conversation, filed by date:

```text
~/.alter-zero/sessions/2026/12/02/rollout-2026-12-02T14-21-07-18ed75c49fd574ee-28d6.jsonl
```

The last part of the name, `18ed75c49fd574ee-28d6`, is the session id. Alter
Zero prints it when you quit:

```text
Resume this session with:
az --resume 18ed75c49fd574ee-28d6
```

The files are plain text and are never deleted for you, so they hold
everything you and the agent wrote, including any command output. Delete old
ones yourself if they hold anything sensitive. Images you paste are kept beside
them in `~/.alter-zero/image-cache/`, which is capped at 512 MiB; the oldest
sessions' images are removed first.

## Switch chats while work continues

Press **←** on an empty composer or run
[`/agents`](using-subagents.md#agent-command-center), even mid-turn. In the
list, press **Enter** or **→** to open a saved chat or return to a
**Live chat**. Press **n** to start fresh. If a plugin change is in progress,
a new local chat waits at **Opening chat…** so its startup hooks see the
finished installation. Press **Esc** to cancel. Joining an existing live
chat doesn't wait for a plugin change. If **Couldn't open chat** names
`plugins.json` or a plugin, restore access to the file or folder, then try
again from the center. The original chat is still available.

Busy chats keep running. If a chat finishes while you're away, its live row
stays until you visit it. Look for **○ Ready** after a successful turn,
**! Error** after a failure, or **● Needs input** if it's waiting for you.
Leaving an idle, recorded chat can return it to the saved list. It stays
live if another terminal has joined it, there's an unsent draft or it's
waiting for an image paste or plugin operation to finish. Quitting stops
the chats this instance runs.

**Chats run here share the current checkout**, even ones saved elsewhere.
A [chat running in another terminal](#a-conversation-open-in-another-terminal)
keeps that terminal's checkout. Switching through `/agents` never restores
files. Avoid having two chats change the same files at once. A new chat
uses the [permission mode](permissions-and-safety.md) specified for this
run or the latest one saved for this directory. Returning to a live chat
keeps that chat's current mode.

The center checks up to 200 recent unarchived chats across directories.
**Inactive** shows saved chats with no live connection. Press **a** then
**y** to archive a saved chat; bring it back under **Archived** in `/resume`.
You can't archive a chat still open here or in another terminal.

## Resume a conversation

| Where you are | How |
| --- | --- |
| In the app | `/resume`, then pick a conversation |
| Starting up, to continue the latest conversation in this directory | `az -c` |
| Starting up, choosing from a list | `az -r` |
| Starting up, with the id from the exit hint | `az -r 18ed75c49fd574ee-28d6` |

The `/resume` picker lists the conversations recorded in this directory, most
recently updated first, one line each: how long ago it was updated (or
started, when you sort by **Created**), then its title, the name it had on the
input box's top border ([Everyday use](everyday-use.md#the-conversations-title)).
A conversation without a title, or any conversation while **Thread title** is
off in `/settings`, shows its first message instead. When the list holds
conversations from more than one directory, each line also names its
directory before the title.

- Type to search. The search matches each conversation's title, its first
  message, its branch, the start of its id (from four characters), and the
  part of its directory that sets it apart from the others listed.
- **↑/↓** (or **Ctrl+P**/**Ctrl+N**) move, and **PgUp**/**PgDn** move a page.
- **Ctrl+O** switches to two lines per conversation, and back: the title
  (or first message), with its age, the directory it ran in if that isn't
  this one or you list **All**, and the git branch it began on underneath.
  The picker remembers your choice for the directory.
- **Ctrl+E** expands the highlighted conversation: its id, when it started and
  was last updated, its directory and branch, and the last few lines of the
  conversation. **Ctrl+E** again folds it.
- **Ctrl+T** shows the highlighted conversation from start to finish, as
  **Ctrl+O** shows the one you're in, opened where it left off. Scroll it with
  **↑/↓**, **PgUp**/**PgDn** and **Home**/**End**, and jump between messages
  with **←/→**. **Enter** resumes it; **Esc** goes back to the list.
- **Tab** and then **←/→** switch between this directory, this repository
  (**Repo**) and **All** directories, between **Active** and **Archived**
  conversations, and between sorting by **Updated** and **Created**. **Repo**
  is offered inside a git checkout: it lists the conversations from any
  directory of the repository and any of its worktrees. Conversations
  recorded by 0.22.0 or earlier don't name their repository, so **Repo**
  lists them only if they ran inside this checkout's folder.
- **Ctrl+A** archives the highlighted conversation, to keep the list short:
  its file moves to `~/.alter-zero/sessions/archived/`, the search line says
  which one went, and it's listed under **Archived** instead. There,
  **Ctrl+A** puts it back, and **Enter** puts it
  back and resumes it. A conversation that is open in another terminal can't
  be archived or put back until it's closed there. To archive the
  conversation you're in, use [`/archive`](#archive-the-conversation).
- **Enter** resumes. **Esc** clears the search and keeps your place, then closes
  the picker.

`/resume` works between turns in the current chat. If someone starts a turn
from another terminal while you're choosing a conversation, the picker keeps
your place. Press **Enter** again after the turn ends. To switch mid-turn,
use [`/agents`](#switch-chats-while-work-continues).

The `/resume` picker reads the 200 most recent conversations, and as many
archived ones. It can't delete one; to do that, delete its file. `-c` and
`-r` with an id don't find an archived conversation; put it back first, or
give `-r` its file's path.

`-r` also accepts a unique start of an id, or a session file's path. To send a
message straight into the conversation you reopen, add it after the id. `-r`
takes the word after it as the id, so `az -r "fix the bug"` looks for a
session with that id:

```bash
az -c "now update the changelog"
az -r 18ed75c49fd574ee-28d6 "where did we leave the migration?"
```

What a resumed conversation brings back:

- The whole conversation, on screen and in the model's context. New turns are
  added to the same file.
- The model, thinking level and speed tier it was using, even if this
  directory now uses another. `ALTER_ZERO_PROVIDER` or `ALTER_ZERO_MODEL` in
  the environment win over it. If its provider is no longer signed in, you're
  told to run `/login`, and the session continues on the current model.
- With [checkpoints](permissions-and-safety.md#undo-file-changes-with-checkpoints)
  on, `/resume` can also restore the session's files. It skips the restore
  while another chat **in this process** is working. Edits made since the
  checkpoint, including work in independent terminals sharing the checkout,
  can be overwritten.

Resuming doesn't change directory. Start Alter Zero in the project the
conversation belongs to.

### A conversation open in another terminal

**Join the live chat with `/agents`.** On Linux and macOS, leave the
original Alter Zero open. Start `az` in another terminal on the same machine,
under the same user account and with the same sessions folder. Open `/agents`,
select the **Live chat** and press **Enter**, even mid-turn.

The ordinary chat opens here, including the reply as it streams. The original
Alter Zero still runs the agent in **its checkout** and is the only one that
saves the conversation. You can type in either terminal right away.

- **You share one composer.** Everyone who joins under your account can see
  and edit unsent drafts and answers. Start a message in one terminal and
  finish it in another. Either can send, steer, answer a question or approve
  a tool. If someone edits the draft before your Enter arrives, check the
  new text before sending again. If **Text not sent** appears, **Ctrl+Y**
  restores your unsent text to the draft without submitting it. Restore it
  before leaving or clearing the chat.
- **Permissions are shared too.** Either keyboard can change the mode or
  remember a rule for the project. [Saved changes](permissions-and-safety.md)
  stay in effect after you leave. Opening the chat alone grants no approval.
- **Slash commands act on the shared chat.** You can open `/model` or
  `/settings` in one terminal and finish the choice in another. **`/clear`
  stops the current turn and clears the transcript for everyone.** You stay
  connected to the same blank composer. The old conversation stays saved;
  the next message starts a new recording.
- **Esc** interrupts a running turn as usual. **Ctrl+T** cycles the model's
  thinking level. Use the original terminal for a rewind, changes to hook
  trust, account-wide plugin and marketplace changes, and
  [commands that require it](commands-and-keys.md#in-a-shared-live-chat).
- **Ctrl+O** opens the full transcript. **Ctrl+D** shows the same model
  context, including instructions and tool results, with stored secrets
  masked. **Tab** switches to the classifier page. Scrolling or changing
  pages here doesn't move the other screen.
- **Pictures** appear in chat and **Ctrl+O** when **Show images** is on.
  Each terminal draws them from the original files at its own cell size.
- **Text pastes** can be up to 1 MiB each. If a paste is too large, try
  smaller pieces. Before pressing **Enter** or **Tab**, change the draft
  or search field from that keyboard. Recalling different text counts;
  moving the cursor or selection doesn't. If you cancel **Ctrl+R**, the
  original draft still needs an edit before you send it.
- To leave without interrupting, press **←** on an **empty** composer or run
  `/agents`. You return to your own selection, search, grouping and filter.
  With text in the box, **←** moves the cursor. **Ctrl+G** leaves from
  anywhere, even if the original has stopped responding. If the original
  exits, switches recordings with `/fork` or `/resume`, or the connection
  drops, you're back at the list too. The chat doesn't start running here.

**If the live chat can't be joined**, for example because the other terminal
runs an older version, `/agents` opens a **Read-only** transcript. For a
temporary failure, go back to the list and open the chat again.
**Following saved updates** shows only what's been recorded, not partial
replies or prompts. **Updates
unavailable** means you're seeing a snapshot. Scroll with **↑/↓**,
**PgUp/PgDn** or **Home**; **End** follows new records again. **←** or
**Esc** returns to your list.

Press **r** to continue here once the other terminal has closed the chat.
If it's still open there, you keep your place without a notice. **f** forks
the latest saved conversation; **n** starts fresh. None of these restores files.

**Resuming is different.** `/resume`, `--resume` (`-r`) and `--continue`
(`-c`) don't join a running chat. If another process holds it, you see the
saved conversation read-only, with this notice where the composer was:

```
  🔒  This conversation is open in another app                      r to retry
      Close it there and press R to continue here.

  r retry · f fork · n new chat · esc other chats · q quit
```

| Key | What it does |
| --- | --- |
| **r** | Try again. Once you've closed the conversation in the other terminal, it opens here, with any turns added there since. Until then the notice stays and says *Still open in another app* |
| **f** | Fork it: continue here in a new conversation that starts as a copy. The other terminal keeps the original |
| **n** | Leave it to the other terminal and start a new, empty conversation here, as `/clear` does |
| **←** | Return to the command center if you have other live chats here |
| **Esc** | Pick another conversation from `/resume` |
| **q**, **Ctrl+C** | Quit |

While the notice is up, this copy of the chat stays read-only. A message
given on the command line (`az -c "now update the changelog"`) waits in the
composer until the conversation opens here, or until **n** starts a new one
to send it in. A headless run (`-p`) can't wait, so it stops with an error
naming the conversation instead.

## Rewind to an earlier message

**Esc Esc** on an empty composer takes back a message and everything after it
([how](everyday-use.md#rewind-to-an-earlier-message)). The message returns to
the composer, the agent forgets the removed part, and the saved file is
rewritten to match. Rewinding restores files only when checkpoints are on
and no other chat in this process is working. It does not check other
processes for edits in the same directory.

## Fork a conversation

`/fork` lets you try another direction without losing the one you're in. You
carry on in a copy: a new conversation, with a session id of its own, that
starts with everything said so far. Nothing on screen changes, and *Forked into
a new conversation* confirms it. The original stays as it was when you forked,
and `/resume` brings it back.

The fork keeps what the conversation had: its model, its task list, and any
shells or agents still running, which report to the fork. With checkpoints on,
rewinding in the fork can still take your files back to a turn before it.

`/fork` works between turns, once you've sent a message. The two conversations
start with the same message, so the `/resume` picker shows the same preview for
both; the one you used last is listed first.

## Work in a separate worktree

`/worktree` moves the session into another checkout of the same git
repository, a git worktree, so two lines of work can go on side by side: the
agent can try something in one while your own checkout stays exactly as it was.
It opens a menu:

- **Continue this conversation** makes a new worktree and carries the
  conversation on there. The original stays saved where it was, and `/resume`
  there brings it back.
- **Start a new conversation** makes a new worktree and starts empty in it.
- **Browse worktrees** lists every checkout of the repository. Pick one to
  continue the conversation there, resume the latest conversation saved in it,
  start a new one there, copy its path, or remove it.

A new worktree checks out the commit you're on, with a detached HEAD, so
changes you haven't committed stay in your checkout; the menu says how many
there are. Run `git switch -c <name>` in the worktree when the work deserves a
branch. New worktrees go under `~/.alter-zero/worktrees` (set
`ALTER_ZERO_WORKTREES_DIR` to keep them elsewhere), and the session lands in
the same subdirectory you were in. Making one runs your git hooks and filters,
Git LFS included, as `git worktree add` would, and **Esc** or quitting cancels
it and removes what it made. They run without your terminal, so one that would
ask for something there, such as ssh wanting a key's passphrase for an LFS
download, fails instead: load the key into your ssh agent first.

After a switch the screen is redrawn with the new directory in the banner, and
a note tells the agent where it is now and where it was. What you saved for the
directory you started in, such as settings, permission rules and the model,
comes with you, along with the permission mode you picked with **Shift+Tab**.
The checkout's own hooks and MCP servers ask to be trusted again, since they
are other files. When you quit, the resume command Alter Zero prints starts
with `-C` and the worktree's path, since your shell is still where you
started.

**Remove** asks first, with Cancel as the default. It runs
`git worktree remove`, so git refuses a worktree with uncommitted or untracked
files and says so; ignored files, such as build output, go with it. The
repository's main checkout, and the one the session is in, can't be removed.

`/worktree` works between turns, only when no other chat, background shell
or subagent **in this process** is working. Let them finish or stop them
first. Check other terminals sharing the checkout separately.

## Start fresh

`/clear` starts a new conversation in a new file. The old one is kept and stays
in `/resume`. Your model, permission mode, rules and input history carry over.

## Archive the conversation

`/archive` starts fresh as `/clear` does, but puts the old conversation away:
its file moves to `~/.alter-zero/sessions/archived/`, and `/resume` lists it
under **Archived** instead of with the others. *Conversation archived — restore
it from /resume* confirms it.

It asks first. **No, don't archive** is highlighted, so **Enter** or **Esc**
keeps the conversation; **↓** and **Enter**, or **2**, archives it. While a
turn runs, the question says that archiving stops it, as `/clear` would.

To bring an archived conversation back, open `/resume`, switch to
**Archived**, and press **Enter** to put it back and resume it, or **Ctrl+A**
to only put it back. `/archive` works once you've sent a message; before that
there is *Nothing to archive*.

## See what fills the context

Every model reads a limited amount of text at once, its context window. Each
request carries the system prompt, your project instructions, the tools on
offer, and the conversation so far.

The footer's top row shows how full the window is at its right edge, for
example `▰▰▱▱▱▱▱▱ 48.2k/200k (24%)`. It turns amber from 75%, and red as
automatic compaction approaches.

`/context` breaks the total down: the system prompt, the tools, MCP tools,
project docs, skills, agent types, secrets, MCP instructions and the messages
themselves, with the free space and the room kept for compaction. Pick a row
with **↑/↓** for its details. It also shows what your provider reported for the
last request, how much of it came from the prompt cache, and the totals since
launch. **Ctrl+D** shows the raw text that was sent.

If a model doesn't report its window size, as some local and custom providers
don't, there's no gauge and no automatic compaction. Set
`ALTER_ZERO_CONTEXT_WINDOW` to the size, in tokens, to get both.

## Keep a long conversation going

When the window fills up, older parts of the conversation are replaced by a
summary so the work can continue.

**Automatic compaction** is on unless you turn off **Auto compact** in
`/settings`. On a 200k-token window, a summary starts being written in the
background at about 110k tokens while the agent keeps working, and replaces
the older part of the conversation at about 170k (85%). You'll see
`Compacting in the background`, then `Summary ready · swaps in at 85%`, and
finally a line such as `● Context compacted · 170k → 82k tokens · 47s ·
background`. The thresholds scale with the window size.

**`/compact`** summarizes right away, between turns. It takes no instructions:
anything typed after it is sent as an ordinary message. To steer what summaries
keep, a `PreCompact` [hook](using-hooks.md) can add instructions.

What the model keeps after a compaction:

- your own recent messages, up to about 20,000 tokens of them
- the summary of everything else
- everything that happened after the compaction
- the system prompt, `AGENTS.md`, and the lists of skills, agents and secrets,
  which are sent fresh with every request

Older replies and tool output are replaced by the summary in the model's
context only. The transcript, **Ctrl+O** and the saved file keep everything,
and rewinding to a message from before the compaction brings the full context
back.

## The session scratchpad

Each launch gets a scratch folder for the agent's temporary scripts, data and
notes, so they stay out of your project:
`$TMPDIR/alter-zero-<uid>/<session>/scratchpad/`, or under `/tmp` when `TMPDIR`
isn't set. Writing there never asks for approval, even in `manual` mode. Alter
Zero doesn't clean these folders up; your system's temporary-file cleanup
does. Set `ALTER_ZERO_SCRATCHPAD=0` to go without one, or
`ALTER_ZERO_SCRATCHPAD_DIR` to choose the folder.

## Related

- [Everyday use](everyday-use.md): interrupting, rewinding and steering.
- [Permissions and safety](permissions-and-safety.md#undo-file-changes-with-checkpoints):
  what checkpoints save and when they can restore files.
- [Connect a model](connecting-models.md#see-how-much-of-your-plan-is-left):
  `/usage` for subscription limits.
