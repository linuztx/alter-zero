# Subagents

The agent can hand a focused job to a subagent: a separate agent with a
context of its own, which works on the job and reports back. Searching a large
codebase, researching a question or trying an approach in parallel then
doesn't fill the main conversation with every file it read. You can watch
each subagent, talk to it, and stop it.

## The built-in agents

| Agent | Use it for | Can it change files? |
| --- | --- | --- |
| `general-purpose` | Open-ended research and multi-step tasks, when you want the conclusion rather than every step | Yes, like the main agent |
| `explore` | Sweeping many files, folders or naming conventions to find where something is | No: it reads and searches only |
| `fork` | Side work that needs everything the conversation has established, such as applying a fix you just agreed on to other files | Yes, like the main agent |

The agent decides when to delegate, but you can ask:

```text
❯ Use explore agents to find every place we parse dates, then fix the timezone bug.
❯ Fork an agent to apply the same fix to the other two parsers while you write the tests.
```

Several subagents can run at once. Most start with only the instructions the
main agent writes for them: they don't see your conversation or the project's
`AGENTS.md`, so the main agent passes on what the job needs.

A `fork` is the exception: a copy of the main agent that starts with the whole
conversation, on the same model, instructions and tools, so a one-line
direction is enough. It can't ask you questions, change the task list or
launch agents of its own; it decides what it can and reports back.

## Follow what they do

Subagents run in the background by default, so the main agent can carry on
while they work. The conversation shows them as one entry, such as
`● 3 background agents launched (↓ to manage · ctrl+o to expand)`, and a line
says when each one finishes. The main agent is told too, and picks up the
results.

While subagents exist, a list of them sits under the footer, with each one's
task, running time and token use. **↓** on an empty composer moves into that
list:

| Key | What it does |
| --- | --- |
| **↑** / **↓** | Choose an agent |
| **Enter** | Open that agent's view. On `● main`, go back to the main conversation |
| **x** | Stop a running agent, or clear a finished one from the list |
| **Esc** | Leave the list |

When the main agent waits for its subagents instead, their progress shows live
in the conversation. **Ctrl+B** sends that group to the background, and the
hint `ctrl+b to run in background` appears after three seconds.

## Agent command center

Press **←** on an empty composer or run `/agents` (`/ag`), even while the
agent works or before the first subagent starts. The footer shows
`← for agents` when the model row has room.

The full-screen list opens on **All**, with your current chat selected. Use
**↑/↓** then **Enter** or **→** to open the main chat, a subagent or a saved
chat. In the list, **n** starts a fresh chat. Opening a row never answers a
pending prompt.

Busy chats keep running. Each **Live chat** row summarizes one other chat
and its subagents. You can return to that chat with **Enter** or **→**, but
can't archive it from the list. The **›** points to your selection. The
mark beside each title stays visible even when the status column won't fit.

| Mark | Status | What it means |
| --- | --- | --- |
| **●** amber | **Needs input** | Open the chat to answer a question or review an approval |
| **!** red | **Error** | A reply, shell command or subagent failed |
| **●** accent | **Working** | Starting or running |
| **○** green | **Ready** or **Done** | The chat is available or the subagent finished |
| **○** dim | **Inactive** or **Interrupted** | A saved chat that isn't live here, or a stopped subagent |

Press **Tab** for **Needs you** to see requests and errors together. If a
chat has both, the request takes priority. Stopped subagents are under
**Ready**, not **Needs you**. Colours follow your theme.

On Linux and macOS, **Live chat** can also mean a
[chat running in another terminal](saving-and-resuming.md#a-conversation-open-in-another-terminal).
**Enter** opens the chat right here. Both terminals share the composer,
including unsent drafts and answers. Either can answer a question, approve a
tool or interrupt a turn with **Esc**. To return to your selection without
interrupting, press **←** on an empty composer or run `/agents`. In a joined
chat, **Ctrl+G** also returns to the list, even from a prompt or pager. The
original terminal keeps running the chat in its own checkout.
[Switching chats](saving-and-resuming.md#switch-chats-while-work-continues)
never restores files.

Press `/` to search or **Ctrl+G** to group by directory or status. **x**
stops a local running subagent on its own row, not a whole **Live chat**. Only
the **↓** list lets you clear a finished one. Press `?` for
[all the keys](commands-and-keys.md#agent-command-center).

## Talk to a subagent

An agent's view shows its own conversation, and the composer's top edge names
its task. There:

- **Enter** sends the agent a message. A running agent reads it at its next
  step; a finished one picks the work up again, with its context intact.
- **Tab** queues a follow-up for when it finishes, and **Alt+↑** takes the last
  one back.
- **Ctrl+O** and **Ctrl+D** show that agent's transcript and its context, and
  the footer's gauge shows how full its context window is.
- **Esc** on an empty composer returns to the main conversation, without
  stopping anything.

The main agent is told about messages you send a subagent directly, so it
isn't surprised by the results.

## Stop a subagent

- **x** on its row in the list stops it.
- Asking the main agent to stop it works too.
- **Esc** in the main conversation stops the subagents the main agent is
  waiting for. Background agents keep running.
- `/clear` stops the subagents in this chat. Quitting stops the chats this
  instance runs, not the ones you've joined in other terminals.

Up to 16 finished agents stay available to message again. None survive a
restart.

## Permissions

Subagents go through the same permission mode and rules as the main agent.
When one needs your approval, the prompt says which, for example
`Create file · from the general-purpose agent`, and stopping an agent withdraws
its prompts. Subagents can't start subagents of their own.

## Define your own agents

An agent definition is a Markdown file with a short header. Save it as
`~/.alter-zero/agents/<name>.md` for yourself, or as
`.alter-zero/agents/<name>.md` in a repository for everyone working on it:

```markdown
---
name: reviewer
description: Reviews a change for bugs, missing tests and unclear names. Use it after a feature is written, before it is committed.
tools: Bash, Read
---

You review code changes. Read the diff with `git diff`, open the files it
touches, and report concrete problems with file and line. Never edit files.
```

| Field | |
| --- | --- |
| `description` | **Required.** What the agent is for and when to use it; the main agent chooses from this |
| `name` | Optional; defaults to the file name. Letters, digits, `_` and single hyphens, at most 64 characters |
| `tools` | Optional. The tools it may use, such as `Bash, Read`; leave out `Write` and `Edit` for a read-only agent. `mcp__github__*` allows every tool from one MCP server. Leave the field out, or use `*`, for every tool |
| `model` | Optional. `inherit` (the default) uses your current model; a model id runs this agent on another model from the same provider |
| `context` | Optional. `fork` makes the agent a copy of the main agent that starts with the whole conversation, like the built-in `fork`. It then always runs on your current model, and its `tools` limit what it may run |

The text under the header becomes the agent's instructions, in place of Alter
Zero's own. Without text, the agent uses the same instructions as the main
agent. In an agent with `context: fork`, the text is read after the note
every fork gets, as a standing instruction such as `Review only; never edit
files.`

A definition nearest your working directory wins over one with the same name
further out, and a project's definition overrides yours, including a built-in.
Definitions are read again before every message, so changes apply straight
away. A file that can't be read shows a red message naming it. Agent files
under `.claude/agents/` aren't read, since their tools and models are meant
for another app.

The built-in agents are files in `~/.alter-zero/agents/` that you can edit.
Like the built-in skills, an edited one is kept when a release updates it,
with the new version saved beside it as `<name>.md.new`.

## Related

- [Everyday use](everyday-use.md#run-things-in-the-background): background
  work in general.
- [Skills](using-skills.md): give an agent `Skill` in its `tools` to let it
  load skills.
- [docs/agents/subagents.md](../agents/subagents.md): how subagents are built.
- [docs/agents/fork-agent.md](../agents/fork-agent.md): how a fork starts from
  the conversation.
