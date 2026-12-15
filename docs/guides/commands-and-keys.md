# Commands and keys

Every slash command, every key and every command-line option, grouped by
where you are when you use them. Inside the app, `/` lists the commands and `?`
on an empty composer shows the most-used keys.

## Slash commands

Type `/` on an empty composer to open the command palette. Keep typing to
filter it; **Enter** or **Tab** runs the highlighted command, so a unique
start is enough: `/co` and **Enter** runs `/copy`. Commands take no arguments.
Once you type a space, the line is an ordinary message to the agent. A word
after `/` that matches no command shows `No matching commands`, and **Enter**
does nothing; add a space and more text to send it as a message instead.

| Command | What it does | More |
| --- | --- | --- |
| `/clear` | Clear the conversation. It starts a new saved session; the old one stays in `/resume`. Mid-turn, it stops the turn first | [Everyday use](everyday-use.md#start-over-or-stop) |
| `/copy` | Copy the last response to the clipboard | [Everyday use](everyday-use.md#review-and-share-the-work) |
| `/export` | Copy or save the conversation as plain text | [Everyday use](everyday-use.md#review-and-share-the-work) |
| `/init` | Create an AGENTS.md contributor guide. Not while a turn runs | [Configure Alter Zero](configuration.md#give-the-agent-project-instructions) |
| `/compact` | Summarize the conversation to free up context. Not while a turn runs | [Sessions](saving-and-resuming.md#keep-a-long-conversation-going) |
| `/context` | Show what fills the context window | [Sessions](saving-and-resuming.md#see-what-fills-the-context) |
| `/usage` | Show your subscriptions' usage limits | [Connect a model](connecting-models.md#see-how-much-of-your-plan-is-left) |
| `/archive` | Archive the conversation and start a new one; the old one is listed under **Archived** in `/resume`. It asks first, and mid-turn it stops the turn | [Sessions](saving-and-resuming.md#archive-the-conversation) |
| `/resume` | Resume a saved chat between turns. Another busy chat in this process blocks checkpoint restores; independent terminals do not | [Sessions](saving-and-resuming.md#resume-a-conversation) |
| `/agents` | Switch chats, join a live chat or start a new one, even mid-turn. `/ag` is enough; `/a` still selects `/archive` | [Agent command center](#agent-command-center) |
| `/model` | Switch the active model | [Connect a model](connecting-models.md#choose-a-model) |
| `/fast`, `/ultrafast`, … | Switch to that speed tier, or back to standard. Listed only when the active model offers the tier | [Connect a model](connecting-models.md#use-a-faster-speed-tier) |
| `/effort` | Choose the thinking effort | [Connect a model](connecting-models.md#set-how-hard-it-thinks) |
| `/fork` | Continue in a copy of the current chat; the original stays in `/resume` as it was. Not while a turn runs | [Sessions](saving-and-resuming.md#fork-a-conversation) |
| `/worktree` | Continue or start fresh in a separate git checkout, or switch to or remove one. Unavailable while any chat, background shell or agent in this process is working | [Sessions](saving-and-resuming.md#work-in-a-separate-worktree) |
| `/diff` | Review Git changes | [Everyday use](everyday-use.md#review-and-share-the-work) |
| `/login` | Sign in, add an API key, or connect a local model | [Connect a model](connecting-models.md) |
| `/settings` | Open settings menu | [Configure Alter Zero](configuration.md#change-settings) |
| `/theme` | Choose the colour theme | [Configure Alter Zero](configuration.md#change-how-it-looks) |
| `/mascot` | Choose the banner mascot | [Configure Alter Zero](configuration.md#change-how-it-looks) |
| `/spinner` | Choose the status spinner style | [Configure Alter Zero](configuration.md#change-how-it-looks) |
| `/hooks` | Browse hooks and trust or stop trusting each one | [Hooks](using-hooks.md) |
| `/skills` | Browse skills and enable or disable each one | [Skills](using-skills.md) |
| `/mcp` | Manage MCP servers | [MCP servers](using-mcp-servers.md) |
| `/plugins` | Browse, install and manage plugins | [Plugins](using-plugins.md) |
| `/donate` | Support the project with a crypto donation | |
| `/sponsor` | Sponsor the developer or get in touch | |
| `/discord` | Join the community on Discord | |
| `/secrets` | Store credentials the agent uses but never sees | [Permissions and safety](permissions-and-safety.md#give-the-agent-credentials-it-never-sees) |
| `/quit` | Exit the app, stopping the chats this instance runs | |

## Keys in the composer

| Key | What it does |
| --- | --- |
| **Enter** | Send. While a turn runs, hand the message to the running turn |
| **Tab** | While a turn runs, queue the message as the next turn |
| **Shift+Enter**, **Alt+Enter**, **Ctrl+J** | New line |
| **↑** / **↓** (**Ctrl+P** / **Ctrl+N**) | On an empty composer, earlier and later messages; in a draft of several lines, move between lines |
| **Ctrl+R** | Search earlier messages |
| **←** alone | On an empty composer outside `!` mode, open the [agent command center](#agent-command-center), even mid-turn |
| **←** / **→** (**Ctrl+B** / **Ctrl+F**) | In a draft, move one character. Ctrl+B moves left only when nothing can go to the background |
| **Alt+B** / **Alt+F**, **Ctrl+←** / **Ctrl+→** | Move one word |
| **Home** / **End**, **Ctrl+A** / **Ctrl+E** | Start or end of the line |
| **Backspace** (**Ctrl+H**), **Delete** | Delete a character. A paste or image placeholder goes as a whole |
| **Ctrl+W** | Delete back to the previous space |
| **Alt+Backspace**, **Ctrl+Backspace** | Delete the previous word |
| **Alt+D**, **Ctrl+Delete** | Delete the next word |
| **Ctrl+U** / **Ctrl+K** | Delete to the start or end of the line |
| **Ctrl+V** (**Alt+V**, **Ctrl+Alt+V**) | Paste an image from the clipboard |
| **Ctrl+C** | Clear the draft. On an empty composer, quit |
| `?` | On an empty composer, show the shortcuts |
| `/` | At the start of an empty composer, open the command palette |
| `@` | Pick a file path |
| `$` | Pick a skill |
| `!` | As the first character, run the line as a shell command |

## Keys anywhere in the conversation

| Key | What it does |
| --- | --- |
| **Ctrl+O** | Open the full transcript in this terminal |
| **Ctrl+D** | Show the context sent to the model; Tab switches to the classifier |
| **Ctrl+T** | Cycle the model's thinking level |
| **Shift+Tab** | Cycle the permission mode: `manual` → `edit` → `auto` → `master` |
| **Ctrl+B** | Move the running command, or the running group of subagents, to the background |
| **↓** | On an empty composer, highlight the background shells in the footer, then the agents; **Enter** opens them |
| **Alt+↑** | On an empty composer, pull the last queued message back to edit |
| **Esc** | Interrupt the running turn; see below for the rest |

**Esc** does the first of these that applies:

1. Closes an open `?`, `/`, `@` or `$` list.
2. Leaves shell mode, on an empty `!` line.
3. Returns from a subagent's view to the main conversation, on an empty
   composer.
4. Interrupts the running turn.
5. On an empty composer with earlier messages, starts a rewind: the first
   press shows `esc again to edit previous message`, the second opens it.
6. With a draft typed, does nothing, so it never throws text away.
7. Otherwise, in a conversation with no messages yet, quits.

## Rewinding

After **Esc Esc**, the transcript opens with your last message highlighted.

| Key | What it does |
| --- | --- |
| **Esc**, **←** | Older message |
| **→** | Newer message |
| **Enter** | Rewind to the highlighted message. While another chat in this process is working, files stay as they are |
| **q**, **Ctrl+O** | Cancel |

## The transcript and context views

**Ctrl+O** opens the transcript and **Ctrl+D** the context view; both fill the
screen.

| Key | What it does |
| --- | --- |
| **↑** / **↓** | Scroll one line |
| **PgUp** / **PgDn** | Scroll ten lines |
| **Home** / **End** | Jump to the top or the bottom |
| **←** / **→** | Previous or next entry: a message, tool call or thought |
| **q**, **Esc**, or the key that opened it | Close |
| **Esc** (transcript, between turns) | Start a rewind instead of closing |
| **Tab** (context view) | Switch to what the `auto` mode reviewer sees, and back |
| **Ctrl+C** | Quits Alter Zero, as there is no draft here to clear. Close with **q** |

## Approval prompts

| Key | What it does |
| --- | --- |
| **↑** / **↓**, **Enter** | Choose an answer and confirm it |
| **1** | Yes, this once |
| **2** | Yes, and don't ask again for commands like it in this directory. On a file change, switch to `edit` mode |
| **3** | No: the agent is told to stop and wait for you |
| **Tab** | Refuse with a note: type what to do instead, then **Enter** |
| **Ctrl+E** | On a command, have the agent explain it first |
| **Shift+Tab** | On a file change, the same as **2**; elsewhere, cycle the permission mode |
| **Esc**, **Ctrl+C** | Refuse and stop the turn |
| **Ctrl+O**, **Ctrl+D** | Look at the transcript or the context before you decide |

## Questions from the agent

| Key | What it does |
| --- | --- |
| **↑** / **↓** | Move between options |
| **Enter** | Choose the option |
| **1**–**9** | Choose a numbered option |
| **Tab**, **←** / **→** | Next or previous question |
| **n** | Add a note, where the question offers it |
| **Esc**, **Ctrl+C** | Decline the questions |

The last two options of every question, **Type something.** and **Chat about
this**, let you answer in your own words.

## Pickers and menus

`/model`, `/resume`, `/settings`, `/theme` and the other pages that take the
composer's place share these keys:

| Key | What it does |
| --- | --- |
| Typing | Filter the list, in the pages that search |
| **↑** / **↓** | Move, wrapping around at the ends |
| **PgUp** / **PgDn**, **Home** / **End** | Jump |
| **Enter** | Choose |
| **Esc** | Clear the search, then close |
| **Ctrl+C** | Close |

Some pages add their own:

| Page | Keys |
| --- | --- |
| `/model` | **Ctrl+R** fetches the model lists again |
| `/resume` | **Tab** then **←/→** switches between this directory, this repository (inside a git checkout) and all sessions, between active and archived conversations, and between sorting by update and creation time; **Ctrl+A** archives the highlighted conversation, or puts an archived one back; **Ctrl+O** shows two lines per conversation, or one; **Ctrl+E** expands the highlighted conversation with its details and last lines; **Ctrl+T** shows the whole conversation before you resume it; **Ctrl+P**/**Ctrl+N** move like **↑**/**↓** |
| `/settings` | **Enter** or **Space** changes the highlighted setting |
| `/skills` | **Enter** or **Space** turns the highlighted skill on or off for this directory |
| `/effort` | **←/→** move the slider, **d** goes back to the model's default |
| `/usage` | **r** refreshes, **c** copies the link to the provider's usage page |
| `/secrets` | **n** adds, **c** copies the placeholder, **d** twice deletes |
| `/export` | **1** copies, **2** saves to a file |
| `/archive` | **1** keeps the conversation, **2** archives it |
| `/worktree` | A digit picks its numbered row; **Esc** steps back one screen, and cancels a worktree being made |

## A conversation open in another app

When you use `/resume` or a command-line option to open a conversation
another terminal owns, the *This conversation is open in another app*
notice replaces the composer. The [agent command center](#agent-command-center)
instead lets you join the running chat when available. On the notice
([more](saving-and-resuming.md#a-conversation-open-in-another-terminal)):

| Key | What it does |
| --- | --- |
| **r** | Try again: the conversation opens here once it's closed in the other terminal |
| **f** | Fork it into a new conversation of your own |
| **n** | Start a new, empty conversation instead, as `/clear` does |
| **←** | Open the command center if you have other live chats here |
| **Esc** | Open `/resume` to pick another conversation |
| **q**, **Ctrl+C** | Quit |
| **Ctrl+O**, **Ctrl+D** | Read the transcript or the context. **Esc** there comes back to the notice; there is no rewind from it |

Other keys and pastes do nothing while the notice is up.

## Searching history (Ctrl+R)

| Key | What it does |
| --- | --- |
| Typing | Search earlier messages |
| **Ctrl+R**, **↑** | Older match |
| **Ctrl+S**, **↓** | Newer match |
| **Enter** | Put the match in the composer to edit or send |
| **Ctrl+U** | Clear the search |
| **Esc**, **Ctrl+C** | Cancel and get your draft back |

## Background shells and agents

**↓** on an empty composer highlights the footer's shell count; **Enter** opens
the list.

| Where | Keys |
| --- | --- |
| The shell list | **↑/↓** choose, **Enter** shows the output, **x** stops the shell, **Esc** closes |
| A shell's output | **←** back to the list, **x** stops it, **Esc**, **Enter** or **Space** closes |
| The agent list (**↓** again) | **↑/↓** choose, **Enter** opens the agent's view, **x** stops a running agent or clears a finished one, **Esc** closes |
| An agent's view | **Enter** sends the agent a message, **Tab** queues one, **Alt+↑** takes the last one back, **Esc** returns to the main conversation |

## Agent command center

**←** on an empty composer or `/agents` opens the full-screen list, even
mid-turn. Each **Live chat** row summarizes another chat and its agents.
The [status marks](using-subagents.md#agent-command-center) distinguish
**● Needs input** from **! Error** under **Needs you**.
[Switching chats](saving-and-resuming.md#switch-chats-while-work-continues)
never restores files. Local chats share this checkout; a chat running in
another terminal keeps its own. While searching, letters and pastes go into
the search.

| Key | What it does |
| --- | --- |
| **↑** / **↓**, **k** / **j**, **Ctrl+P** / **Ctrl+N** | Move between rows |
| **Home** / **End**, **g** / **G** | Jump to the first or last row |
| **PgUp** / **PgDn** | Move a page |
| **Tab** / **Shift+Tab** | Cycle forward or back through **All**, **Needs you**, **Working**, **Ready**, **Inactive** |
| **Ctrl+G** | Group by **Directory** or **Status** |
| `/` | Search by title, prompt preview, directory, branch or ID. For saved chats, type at least four characters from the start of the ID |
| **Enter** (or **→** in the list) | Open a chat or subagent. On a **Live chat** in another terminal, join it here |
| **n** (list only, not search or help) | Start a fresh chat without stopping the current one |
| **x** | Stop a local running subagent on its own row, not a whole chat |
| **a** then **y** | Archive a saved chat, never a **Live chat** or one open elsewhere. Restore it in `/resume` under **Archived** |
| `?` | Show help; ↑/↓ scroll it on a short screen |
| **Esc** | Cancel opening a saved chat, or clear the search or leave help, then close |
| **Ctrl+C** | Close the center without quitting |

### In a shared live chat

On Linux and macOS, [joining another terminal's chat](saving-and-resuming.md#a-conversation-open-in-another-terminal)
opens the ordinary chat here. You share the [composer](#keys-in-the-composer),
unsent drafts, questions and approvals. Use **Enter** to send or steer,
**Tab** to queue a follow-up and **Esc** to interrupt a turn. **Ctrl+T**
cycles thinking. **Ctrl+O** opens the transcript and **Ctrl+D** shows the
chat's context. Press **Tab** there to see the classifier page. Scrolling
and switching pages affect only your terminal. **Shift+Tab** changes the
[permission mode](permissions-and-safety.md) for the original project,
even after you detach.

Use `/` as usual. Either keyboard can open and use `/model`, `/settings`,
`/theme` or `/context`. **`/clear` starts a fresh conversation for everyone**
without disconnecting anyone. The previous chat stays saved.

Run `/login`, `/secrets`, `/mcp`, `/worktree`, `/diff`, `/resume`, `/fork`
and `/archive` in the original terminal. A joined terminal tells you where
to run them. If turning on Hooks or MCP in `/settings` opens a review,
finish it in the original terminal. Either keyboard can browse `/hooks`
and `/plugins`, and turn an installed plugin on or off for this project.
Change hook trust, install, update or uninstall plugins, and manage
marketplaces in the original terminal. `/quit` in a joined terminal leaves
the chat, not the writer.

**←** on an empty composer or `/agents` returns to your own selection,
search, grouping and filter. In a draft, **←** moves the cursor. **Ctrl+G**
returns you to the list even from a draft, prompt or pager, or if the
original stops responding. A disconnect also returns you to the list.

If another keyboard changes the draft, a checkbox or the selected file or
skill before your key arrives, review the change before confirming again.
If you see **Text not sent**, press **Ctrl+Y** to paste your unsent text
back into the composer. This never submits it. Leaving or clearing the chat
discards the held text. Paste up to 1 MiB at a time.
After a refusal, change the active field before **Enter** or **Tab**.
A smaller paste, typing in a search field or recalling a different draft
counts. Moving the cursor or highlight doesn't. Cancelling **Ctrl+R**
restores the draft, so you still need to edit it before sending.

### In the read-only saved transcript

These keys apply only when `/agents` can't join the running chat, for
example because the other terminal runs an older version. Typing and
pasting never reach either chat.

| Key | What it does |
| --- | --- |
| **↑/↓**, **PgUp/PgDn**, **Home** | Scroll by line, by page or to the top |
| **End** | Follow saved updates again, or jump to the bottom of a snapshot |
| **←**, **Esc**, **q** | Return to the same list and selection. **→** does nothing |
| **r** | Retry opening here; if the writer still holds the file, keep reading |
| **f** | Fork the latest saved conversation into a separate chat |
| **n** | Start a new chat |

## The `/diff` viewer

| Key | What it does |
| --- | --- |
| **1** / **2** / **3** / **4** | All changes, unstaged, staged or untracked |
| `/` | Filter the file names |
| **Tab**, **Shift+Tab** | Switch between the file list and the patch |
| **↑** / **↓**, **k** / **j** | Move |
| **PgUp** / **PgDn** | Page |
| **Home** / **End**, **g** / **G** | Jump to the start or end |
| `[` / `]` | Previous or next file |
| **n** / **N** | Next or previous hunk |
| **←** / **→**, **h** / **l** | Scroll the patch sideways |
| **r** | Reload |
| **q**, **Esc**, **Ctrl+C** | Close |

## When a key doesn't work

- **Shift+Enter** needs a terminal that reports it separately from Enter, such
  as kitty or Ghostty. Everywhere else, use **Ctrl+J** or **Alt+Enter**.
- **Alt** shortcuts on macOS (**Alt+↑**, **Alt+B**, **Alt+F**) need the
  terminal to send Option as Meta, a setting in the keyboard preferences of
  Terminal and iTerm2.
- **Cmd+V** on macOS pastes text through the terminal's own menu. Use
  **Ctrl+V** for images.
- A terminal or multiplexer that keeps **Ctrl+V** for itself leaves
  **Alt+V** and **Ctrl+Alt+V** for images.

## Command-line options

`az --help` prints:

```text
Usage: az [OPTIONS] [PROMPT]
       az -p [OPTIONS] [PROMPT]
       az mcp <COMMAND>
       az plugin <COMMAND>
       az update

Commands:
  mcp                            Manage MCP servers in the user config file —
                                 see az mcp --help
  plugin                         Install and manage plugins and marketplaces —
                                 see az plugin --help
  update                         Install the newest release over this binary,
                                 if one is out (the checksum-verified installer)

Arguments:
  [PROMPT]                       First message of a new conversation, or the
                                 next of the one --continue/--resume reopens

Options:
  -c, --continue                 Continue the most recent conversation recorded
                                 in this directory
  -r, --resume [ID]              Resume a conversation by the id the exit hint
                                 prints — or pick it from a list, given no ID
  -C, --cwd <DIR>                Run in DIR instead of the current directory
      --permission-mode <MODE>   manual, edit, auto or master, for this run only
      --system-prompt <TEXT>     Use TEXT as the system prompt for this run, in
                                 place of the built-in one
      --system-prompt-file <PATH>
                                 The same, with the prompt read from PATH
      --append-system-prompt <TEXT>
                                 Add TEXT to the system prompt for this run
      --append-system-prompt-file <PATH>
                                 The same, with the text read from PATH
  -h, --help                     Print help
  -V, --version                  Print version

Print mode:
  -p, --print                    Answer PROMPT (or stdin) with no screen: the
                                 answer on stdout, problems on stderr, then exit
      --output-format <FORMAT>   text (the answer), json (one result object) or
                                 stream-json (one event per line)
      --max-turns <N>            Stop after N model replies
      --verbose                  Log each step of the run to stderr
```

Some examples:

```bash
az "fix the failing test"            # start with a first message
az -c                                # continue the last conversation here
az -c "now review the changes"       # ...and send it a message
az -r                                # pick a conversation to resume
az --resume 18ed75c49fd574ee-28d6    # resume one by its id
az -C ~/projects/api                 # work in another directory
az --permission-mode manual          # ask before everything, this run only
```

The subcommands have their own pages:

- `az mcp` adds, lists and removes MCP servers:
  [MCP servers](using-mcp-servers.md#manage-servers-from-the-command-line).
- `az plugin` installs and manages plugins and marketplaces:
  [Plugins](using-plugins.md#manage-plugins-from-the-command-line).
- `az update` installs the newest release on Linux and macOS. On Windows it gives manual update instructions: [Update Alter Zero](updating.md).
- `alter-zero -p` answers one prompt with no screen, for a script or a CI job:
  [Scripting and CI](scripting-and-ci.md).

Settings you can pass as environment variables are listed in
[Configure Alter Zero](configuration.md#environment-variables).
