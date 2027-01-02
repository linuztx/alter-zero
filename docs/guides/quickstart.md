# Quickstart

Your first session with Alter Zero, from launch to a finished task, in about
five minutes. You need Alter Zero installed
([Install Alter Zero](installation.md)) and a terminal open in a project
folder.

## 1. Start it in your project

```bash
cd ~/projects/my-app
az
```

`az` is the short name the install scripts add for `alter-zero`. If your
install has no `az`, or `az` starts another program such as the Azure CLI,
type `alter-zero` instead, here and wherever these guides say `az`
([The `az` command](installation.md#the-az-command)).

The agent works in the directory you start it from: it reads and edits files
there and runs commands there. To start it somewhere else without changing
directory, pass `-C <dir>`.

You land on a short banner, the composer where you type (`❯`), and a footer
under it:

```text
──────────────────────────────────────────────────────────────
❯
──────────────────────────────────────────────────────────────
  ◆ dummy_model_name
  ▸ ~/projects/my-app ⎇ main                           ⏵⏵ auto
```

The footer has two rows. The top one, behind `◆`, names the model, with the
provider it comes from in parentheses once you connect one, and, once
its context window's size is known, how full that window is; the bottom one,
behind `▸`, names the directory, its git branch if it has one, and the
permission mode (`auto` until you change it). On a narrow screen the footer
shortens a long path or branch in the middle (`~/…/my-app ⎇ fix/…menu`),
keeping the directory's name whole when it fits.

Three keys are worth knowing from the start: `/` lists the commands, `@`
picks a file, and `?` on an empty composer shows every shortcut.

## 2. Look around in the offline demo

Until you connect a model, Alter Zero runs an offline demo; that is why the
footer says `dummy_model_name`. Type anything and press **Enter** to watch a
scripted turn: the agent reads a file, edits it, runs it, and reports back.
The demo's turns are scripted, so they don't change your files.

While it runs, notice how the work appears:

- The status line says `Thinking for 1s` while the model thinks. Its reasoning
  is hidden unless you turn **Hide thinking** off in `/settings`.
- Each tool call gets its own cell: `Read`, `Edit` with a diff of the change,
  `Bash` with the command's output.
- Anything collapsed says `(ctrl+o to expand)`. **Ctrl+O** opens the full
  transcript; **q** closes it.

## 3. Connect a model

Run `/login`. It offers three ways in:

| Choice | Use it for | Options |
| --- | --- | --- |
| **Sign in with an account** | A subscription you already pay for | Anthropic Console, ChatGPT Codex, ClinePass, GitHub Copilot, Google Antigravity, Meta Muse, xAI Grok |
| **Sign in with an API key** | Pay-as-you-go API access | Agent Zero API, Anthropic, Cline, Meta, Ollama Cloud, OpenRouter, Venice |
| **Sign in with a local model** | A model server on your own machine | Llama.cpp, LM Studio, Ollama |

Follow the prompts. An account sign-in shows a link to open in your browser,
with a one-time code to enter there for some providers. An API key is pasted
in. A local server's address is tested before it is saved. Keys and tokens are
kept in `~/.alter-zero/.env`, outside your repository.

Then run `/model` and choose a model. The choice applies to this session and to
new ones started in this directory, so you pick once per project.

[Connect a model](connecting-models.md) walks through each sign-in, and shows
how to connect with environment variables instead.

## 4. Give it a task

Describe what you want in plain language and press **Enter**. Concrete tasks
work best: say what to change, where, and how to check it.

```text
❯ The date picker in @src/components/DatePicker.tsx ignores the min date. Find why,
  fix it, and run the component's tests.
```

Typing `@` opens a file picker, so you can name files without typing whole
paths. The agent then works step by step in front of you: it reads code, edits
files (each edit shown as a diff), runs commands with their output streaming
in, and keeps a checklist for longer jobs.

## 5. Choose what needs your approval

The last word in the footer is the permission mode, and it decides what the
agent may do without asking. **Shift+Tab** cycles through the four:

| Mode | File changes | Commands |
| --- | --- | --- |
| `manual` | Ask first | Ask first |
| `edit` | Run | Ask first |
| `auto` (the default) | Run | Read-only ones run; a reviewer model checks the rest, letting through routine work and what you asked for, and refusing anything else that is risky, with the reason shown |
| `master` | Run | Run |

For a first task, `manual` lets you see every step before it happens. When
something needs your approval, a prompt replaces the composer and shows
exactly what will run:

```text
 Bash command
   npm test -- DatePicker
 This command requires approval
 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and don't ask again for: npm test *
   3. No
 Esc to cancel · Tab to amend · ctrl+e to explain
```

| Key | What happens |
| --- | --- |
| **Enter** or **1** | Run it this once |
| **2** | Run it, and don't ask again in this directory for commands like it |
| **3** | Refuse; the agent is told to stop and wait for you |
| **Tab** | Refuse with a note: type what to do instead, and the agent reads it |
| **Ctrl+E** | Have the agent explain the command before you decide |
| **Esc** | Refuse and stop the turn |

A file change asks the same way, with the new file or the diff above the
choices. Its option 2 switches to `edit` mode instead, so later file changes
go through without asking.

[Permissions and safety](permissions-and-safety.md) explains the modes and the
reviewer in full, and how rules are kept for each project.

## 6. Steer it while it works

You don't have to wait for a turn to finish:

- **Type and press Enter** to hand the agent a message mid-turn, such as
  "use the existing helper in utils.ts instead".
- **Tab** queues your message as the next turn instead.
- **Esc** interrupts the turn. Tell the agent what to do differently and carry
  on.

## 7. Finish, and pick it up later

Type `/quit` or press **Ctrl+C** (the first press clears a draft, if you have
one). Alter Zero prints how to come back:

```text
Resume this session with:
az --resume 18ed75c49fd574ee-28d6
```

Every conversation is saved. Next time, `az -c` continues the most recent
conversation in this directory, `az -r` lets you pick one from a list, and
`/resume` does the same from inside the app. A resumed conversation comes
back on the model it was using.

## Next steps

- [Everyday use](everyday-use.md) — mentions, shell commands, images, rewinding
  and background work; [Commands and keys](commands-and-keys.md) lists every
  shortcut.
- [Permissions and safety](permissions-and-safety.md) — choose how much the
  agent may do on its own, and turn on checkpoints so a rewind restores your
  files.
- [Configure Alter Zero](configuration.md) — settings, themes, where everything
  is stored, and an `AGENTS.md` (run `/init`) that tells the agent how your
  project works.
