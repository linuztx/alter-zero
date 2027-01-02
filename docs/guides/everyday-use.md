# Everyday use

The habits that make working with the agent smooth: writing requests, pointing
at files, running your own commands, pasting screenshots, steering a turn
that's already running, and reviewing what changed. Every key is listed in
[Commands and keys](commands-and-keys.md); this page shows when to reach for
them.

## Write a request

Type in the composer and press **Enter** to send. To start a new line instead,
press **Shift+Enter**, **Alt+Enter** or **Ctrl+J**. Shift+Enter needs a
terminal that reports it, such as kitty or Ghostty; Ctrl+J works in every
terminal.

The composer edits like a shell prompt: **Ctrl+A** and **Ctrl+E** jump to the
start and end of the line, **Alt+B** and **Alt+F** move by word, **Ctrl+W**
deletes the word before the cursor, and **Ctrl+U** and **Ctrl+K** delete to the
start or end of the line.

A paste longer than 1,000 characters shows as a placeholder such as
`[Pasted Content 4210 chars]`, so a log or a stack trace doesn't bury what you
type around it. The whole text is sent, and one **Backspace** removes the
whole paste.

**↑** and **↓** on an empty composer bring back earlier messages, and **Ctrl+R**
searches them as you type. The history is shared by all your sessions and
folders.

## Take the suggested message

When a reply is finished, the message you are likely to send next appears dim in
the empty input box: the answer to the question it ended on, say, or the next
step of the plan.

- **Tab** takes it. It is yours to edit then, and **Enter** sends it.
- Type anything else and it is gone. Delete what you typed and it is back.

Nothing is ever sent for you, and when nothing obvious comes next the box stays
empty.

Each finished turn asks the model you are using for one, with your newest
messages, its replies and what you answered to its questions, about 12 KiB at
most. It isn't asked while you have something typed. GitHub Copilot doesn't count it
as a message of yours. Turn it off with **Prompt suggestions** in `/settings`, or
name a cheaper model from the same provider with
`ALTER_ZERO_PROMPT_SUGGESTION_MODEL`.

## Set a goal

Describe the task and how the agent can verify that it has finished.

```text
/goal Fix the failing parser tests and verify the full suite passes
```

`/goal` sends your objective and its **active** status together, so the
agent can start without looking up the goal. Press **Ctrl+D** to see the
message. With tools enabled, the agent can start another turn after a
progress report. It stops when it marks the goal complete, gets stuck or
you pause it. Automatic turns use your provider and the same permissions
as your other requests. Queued messages take priority. The offline demo
answers once per request. If Tools is off, turn it on in `/settings`
before starting or resuming a goal.

The conversation shows your objective once, under **● Goal set**. Saving
an edit shows the revised text under **● Goal updated**. Pausing, resuming
and clearing each leave a one-line confirmation. You can read those
entries later with **Ctrl+O**, even after clearing the goal. As you scroll
through a long objective, its heading stays visible. **Goal instructions**
shows what the agent received after a change in a `goal_update` block.
Pausing stops goal work, but you can still ask unrelated questions.

Type `/goal` and a space to see the controls. Use **↑/↓** or **Ctrl+P/N**
to choose one, **Tab** to fill it and **Enter** to run it. Enter always
uses the text in the composer. For example, `/goal pause the rollout`
sets a new objective. Only the word `pause` by itself pauses the current
one. As in Codex, `/goooal` also works.

| Command | Result |
| --- | --- |
| `/goal` | Show the objective, status, time spent and tokens used |
| `/goal clear` | Remove the goal and keep the conversation |
| `/goal edit` | Edit the current text. **Ctrl+J** adds a line, **Enter** saves and **Esc** cancels |
| `/goal pause` | Let the current reply finish and stop further goal turns |
| `/goal resume` | Continue work on the saved objective |

To stop a running turn immediately, press **Esc** with the suggestions
closed. **Ctrl+C** on an empty composer also interrupts a running goal.
Either key pauses the active goal. Press **?** on an empty composer to
see these shortcuts. If you interrupt while a prompt hook is still
reviewing a new goal, the command returns to the composer for revision.

Each conversation has its own goal. Reopening the conversation with
`/resume` brings the goal back. Replacing an unfinished goal asks for
confirmation. Editing a paused goal keeps it paused.

The footer shows the goal's status. If the agent stalls or hits a
provider limit, resolve the cause and run `/goal resume`. You can also
ask the agent in an ordinary message to create a goal with a token budget.
At that limit the agent can finish its current reply, and automatic turns
stop. To start with a new budget, set a new goal. Editing the old one
keeps its usage.

## Point at files with `@`

Type `@` followed by part of a file name. A picker lists matching files and
folders under the working directory; **↑/↓** choose and **Tab** or **Enter**
inserts the path:

```text
❯ Why does @src/parser/lexer.rs reject tabs?
```

The path is plain text in your message. Nothing is attached: the agent reads
the file itself if it needs to. The picker skips hidden files and folders and
anything inside `node_modules` or `target`, and it doesn't read `.gitignore`.

## Run a skill with `/`, or mention one with `$`

Open a message with `/` and a skill's name to run it:
`/web-search what changed in the latest Rust release?`. Its instructions are
loaded before the agent reads your message. `/` lists your skills under the
commands, and **Enter** on one fills in its name.

Anywhere in a message, `$` lists the same skills to mention one: the agent
sees the name and decides whether to load it. [Skills](using-skills.md) covers
the built-in ones and writing your own.

## Run a command yourself with `!`

Start a line with `!` to run a shell command without involving the model. The
prompt turns red and the footer shows `Shell mode`:

```text
! git log --oneline -5
```

The command runs in the working directory with `sh -c` on Linux and macOS,
or with Windows PowerShell on a native Windows build. Its output appears in the
conversation. The agent sees it along with your next message, so `!npm test`
followed by "fix what failed" works.

On Windows, try `!Get-ChildItem`. The agent also uses PowerShell instead of
Bash. It can wait on or stop background jobs, but it can't type into a Windows
child process; use a separate terminal for prompts, REPLs and full-screen tools.

The command has no terminal input, so programs that prompt, such as `sudo` or
an `ssh` password, fail at once. Run those in another terminal. **Backspace**
or **Esc** on an empty `!` line leaves shell mode.

## Paste a screenshot

Copy an image and press **Ctrl+V** in the composer (**Alt+V** and
**Ctrl+Alt+V** work too, for terminals that keep Ctrl+V for themselves). It
appears as `[Image #1]`, and the picture is shown under your message once you
send it.

- On macOS, use **Ctrl+V**: Cmd+V belongs to the terminal's own Paste menu.
- A file copied in your file manager pastes as that image.
- No clipboard tools need installing, but there must be a desktop clipboard to
  read. Over SSH or inside a container there usually isn't one: save the image
  somewhere the agent can reach and ask it to read that path instead.
- The model must accept images. If it can't, Alter Zero warns you when you
  paste, and you can switch models with `/model`.

Pictures are drawn as real images in kitty, Ghostty, iTerm2, WezTerm and other
terminals that support an image protocol, and as coloured block characters
everywhere else. To get real images inside tmux, see
[Troubleshooting](troubleshooting.md).

## Steer the agent while it works

You can keep typing while a turn runs:

- **Enter** hands your message to the running turn. It waits above the
  composer and reaches the agent after its current step, so "use the helper in
  `utils.ts` instead" lands before the next file is written.
- **Tab** queues your message as the next turn instead, to run once this one
  finishes.
- **Alt+↑** on an empty composer pulls the last queued message back so you can
  edit it.
- **Esc** interrupts the turn. The partial reply stays, any running tool call
  is marked `Interrupted by user`, and the next queued message, if any, starts
  straight away. If you interrupt before anything happened, your message comes
  back to the composer.

Slash commands run at once, even mid-turn: `/model`, `/effort`, **Ctrl+T** and
**Shift+Tab** take effect from the agent's next request.

## Rewind to an earlier message

To take back a message, and everything after it, press **Esc** twice on an
empty composer. The first press shows `esc again to edit previous message`; the
second opens the transcript with your last message highlighted.

- **Esc** or **←** moves to an older message, **→** to a newer one.
- **Enter** rewinds to the highlighted message: it and everything after it are
  removed, and its text returns to the composer to edit and send again.
- **q** cancels.

The screen comes back at once. In a long conversation the scrollback above it
fills in behind it, which takes a few seconds over ssh. You can type meanwhile.

The agent forgets the removed part of the conversation, but **files on disk are
not changed**. To have a rewind put your files back too, turn on checkpoints:
see [Permissions and safety](permissions-and-safety.md#undo-file-changes-with-checkpoints).

## Look closer at what happened

The conversation keeps tool calls short: a run of reads, searches and commands
folds into one line such as
`Read 1 file, listed 1 directory (ctrl+o to expand)`, and long output is cut
after a few lines.

With **Verbose output** off, a file preview waits for the file path.
Scratchpad writes then join the tool group directly. If the model sends
the contents first, press **Ctrl+O** to see them while the path arrives.

The model's reasoning is hidden: the status line says `Thinking for 3s` while
it thinks. To see it, set **Hide thinking** to `off` in `/settings`. From
the next thought on, it streams above the input box, then collapses to a
`Thought for 3s` line that **Ctrl+O** expands. A quick thought goes straight
to that line. With **Verbose output** off, the preview and the timer appear
after 150 ms.

When a long command ends in `…`, the preview can shorten a little more
to keep the elapsed time and line count on the same row as output arrives.

- **Ctrl+O** opens the full transcript with every call and its whole output.
  **↑/↓** scroll, **←/→** jump between entries, and **q** closes it.
- **Ctrl+D** shows exactly what is sent to the model. **Tab** switches to what
  the `auto` mode reviewer sees.
- `/context` breaks down what fills the context window
  ([Sessions](saving-and-resuming.md#see-what-fills-the-context)).
- **Verbose output** in `/settings` gives every call its own cell, and
  turning **Hide thinking** off shows the model's reasoning.

Finished output is part of your terminal's own scrollback, so scroll it with
your terminal as usual.

## Run things in the background

A long command doesn't have to hold up the conversation. While it runs, press
**Ctrl+B**. After three seconds the command shows `ctrl+b to run in background`
on the same row if there's room; the shortcut works right away, even if the
hint is hidden. The command keeps running, the agent carries on, and the
footer counts it as `· 1 shell`.

- **↓** on an empty composer highlights that count, and **Enter** opens the
  list: each shell's command and how long it has been running, with what the
  highlighted one is for and who started it underneath: you, the main agent
  or a subagent.
- Shells that have finished are behind the list's last row,
  `Earlier in this session (3)`. **Enter** on it shows how each ended:
  `✔ exit 0`, `✘ exit 101` or `✘ stopped`. The list opens only while a shell
  is running, so once the last one has finished you can get back to them when
  the next one starts.
- **Enter** on a shell shows its whole command and its last ten lines of
  output, as they arrive while it runs. A line too long for the box keeps its
  start and its end. **←** goes back to the page before, and **Esc** closes
  the list so you can keep typing.
- Press **x** in the list or on a shell's page to stop the shell.
- When it finishes, a line such as
  `● Background command "Run the dev server" completed (exit code 0)` says so,
  and the agent is told.
- When it stops to ask for something, a line such as
  `● Background command "Set up the project" is waiting for input` says so,
  and the agent is told so that it can answer. You can't type into it yourself.
- **Ctrl+B** also sends a running group of subagents to the background.
- A long job that an MCP server works on is in the same list, and the footer
  counts it as `· 1 MCP task`. A remote server goes on with it when you quit
  ([Long-running jobs](using-mcp-servers.md#long-running-jobs)).
- Background shells end when you quit or run `/clear`. The list is saved with
  the conversation, so resuming it brings the finished ones back, with any
  that were still running when you quit as `✘ stopped`.

## Answer the agent's questions

Sometimes the agent stops to ask, with a few options to choose from. Use **↑/↓**
and **Enter** to answer, **Tab** to move between questions, or pick
**Type something.** to answer in your own words. **Esc** declines. A question
nobody answers times out after 10 minutes; change that with **Ask timeout** in
`/settings`.

## Follow its progress

While a turn runs, the status line above the composer shows how long it has
been working, the tokens moving each way, and `esc to interrupt`. Multi-step
work gets a checklist under it: `◼` marks the step in progress, `◻` the steps
waiting, and `✔` the finished ones. After a few seconds a tip
may appear there, with a new one every 15 seconds; turn those off with **Show
tips** in `/settings`.

When the turn ends, the status line leaves a dim summary in the conversation:
how long the turn took, when it finished on your clock, and the tokens it
used, as in `✻ Glimmered for 3s · 11:14 PM · 1.2k tokens`. It opens on a
small star, so you can see where each turn ended when you scroll back. A
conversation you resume on a later day names the day as well
(`Dec 17 at 11:58 PM`).

## The conversation's title

After each message you send, the model is asked for a short title, beside the
turn, and it appears on the input box's top border:

```
──────────────────────────────────────── Current world chess champion ─
❯
───────────────────────────────────────────────────────────────────────
```

The title stays while you stay on the subject and changes when you move to
something else. One too long for half the border is cut short with `…`.
`/clear` and a rewind start over without one. The title is saved with the
conversation, so `--continue`, `--resume` and `/resume` bring it back, and
`/fork` keeps it. The `/resume` picker lists each conversation under its
title, and still finds it when you search for what you first asked
([Sessions](saving-and-resuming.md#resume-a-conversation)). In an agent's view
the border names that agent instead.

Each title is a small extra request to your model, which GitHub Copilot does
not bill as a premium request. Turn titles off with
**Thread title** in `/settings`, or name a cheaper model from the same provider
with `ALTER_ZERO_THREAD_TITLE_MODEL`. While titles are off, `/resume` lists
conversations by their first message.

## Catch up after a break

`/recap` asks the model where the work stands and puts the answer in the
conversation:

```
● Recap · 4s
  ⎿  You are moving the login flow to OAuth. The callback route and the token refresh are written and their
     unit tests pass, but nothing has run against the real provider yet.
     Next: Decide whether existing sessions are signed out when this ships.
```

It covers what you set out to do, what is finished, what is still open, and
the next step when the conversation names one. You can keep typing while it is
written: `● Recapping… (3s)` counts how long it has been, and the finished one
says how long it took. **Esc** stops it, and so does sending a message.

You also get one without asking. When you have been away for five minutes and
the agent has nothing left to do, a recap is written for you to find when you
come back. A shell in the background, such as a dev server, does not hold it
off; an agent still working there does. It needs at least three finished
turns, and two more before the next one. Come back sooner and none is
written.

- You are away once the terminal has lost the focus. Some terminals don't say
  that they did, and there it is five minutes without a key, so you may get
  one while you read. tmux is one of them until you add
  `set -g focus-events on` to `~/.tmux.conf`, reload it with
  `tmux source-file ~/.tmux.conf`, then detach and attach again.
- The recap is for you. The model never reads it, so it changes nothing about
  what the agent does next. It is saved with the conversation, and `/resume`
  brings it back.
- Each one is a small extra request to the model you are using, at that
  model's default thinking effort, or without thinking if you have turned it
  off. A web search you switched on in your provider's settings is left out of
  it where the app knows the setting by its name. GitHub Copilot counts a
  `/recap` like a message you send, and doesn't count the ones you didn't ask
  for.
- **Auto recap** in `/settings` makes the five minutes longer, up to an
  hour. `never` stops the ones you didn't ask for; `/recap` still works.

## Review and share the work

- `/diff` opens your Git changes, staged, unstaged and untracked, in a
  full-screen viewer. **1**–**4** filter them, **/** searches file names,
  **[** and **]** move between files, **n** and **N** between hunks, and **q**
  closes it. It only reads; it never stages or changes anything.
- `/copy` copies the agent's last reply as Markdown. It reaches your clipboard
  over SSH and inside tmux too.
- `/export` copies the whole conversation as plain text, or saves it as
  `conversation-YYYY-MM-DD-HHMMSS.txt` in the working directory.
- Links in replies are clickable in terminals that support it, and so is the
  file path in a `Read`, `Write` or `Edit` header. While a reply is still
  arriving, a link shows only its label until its whole address is in, so a
  table of links doesn't stretch and then snap back; a link with no label
  shows its address as it arrives.

## Answer the author

Now and then the person who makes Alter Zero has something to say or to ask:
a release, a yes or no, a poll. A line over the empty input box says so.

```
● Would you use a plugin marketplace?
  ⎿  A question from the author · Enter to answer · Esc to hide
```

- **Enter** opens it in the box's place. Press **y** or **n**, a digit, or
  **↑/↓** to pick, **Tab** to add a note in your own words, and **Enter** to
  send. Some questions take only a written reply.
- **Esc** puts the line away for good. Typing leaves it alone: with something
  in the box, Enter and Esc do what they always do. Once you send a message it
  is gone until the next launch.
- `/announcements` shows what is open at any time, including what you hid. An
  answer can be changed there until the question closes.

An answer goes with the app version, your operating system and the country you
connect from. It isn't tied to your telemetry id or to any other answer.
Nothing is sent until you press Enter on one.

To stop them, set **Announcements** to `off` in `/settings`, which is kept for
every directory, or start a run with `ALTER_ZERO_ANNOUNCEMENTS=0`.
[`TELEMETRY.md`](../../TELEMETRY.md#announcements) shows both requests whole.

## Start over or stop

- `/clear` empties the conversation and starts a new saved session. The old one
  stays available in `/resume`. It also stops background shells and subagents,
  but keeps your draft, your input history, the model and the permission mode.
- `/archive` starts over the same way once you confirm, and files the old
  conversation under **Archived** in `/resume`
  ([more](saving-and-resuming.md#archive-the-conversation)).
- `/quit`, or **Ctrl+C** on an empty composer, quits. Alter Zero prints the
  `az --resume` command that brings the conversation back.

## Related

- [Commands and keys](commands-and-keys.md): every command and key, by where
  you are.
- [Permissions and safety](permissions-and-safety.md): what the agent may do
  without asking.
- [Sessions: save, resume, rewind](saving-and-resuming.md): coming back to a
  conversation, and keeping a long one within the context window.
