# Commands and keys

Every slash command, every key and every command-line option, grouped by
where you are when you use them. Inside the app, `/` lists the commands and `?`
on an empty composer shows the most-used keys.

## Slash commands

Type `/` on an empty composer to open the command palette. Keep typing to
filter it. **Enter** runs the highlighted command, so `/co` and **Enter**
runs `/copy`. **Tab** also runs the command, except on `/goal`, where it
adds a space for the objective or a control, and on an MCP prompt that takes
arguments. On `/cd`, **Tab** adds a space for the path, and so does **Enter**
until the name is typed in full. For other commands a space turns the line into
an ordinary message.
If you see `No matching commands`, **Enter** does nothing until you change the
input. A path such as `/etc/hosts` is a message, not a command.

Your [skills](using-skills.md#run-a-skill-by-name) are listed under the
commands. **Enter** or **Tab** on one fills in its name, and the message you
then send, such as `/web-search the newest Postgres release`, runs it. The
[skills](using-mcp-servers.md#use-a-servers-skills) and
[prompts](using-mcp-servers.md#run-a-servers-prompts) your MCP servers offer
come last.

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
| `/resume` | Resume a saved chat. Not while a turn runs | [Sessions](saving-and-resuming.md#resume-a-conversation) |
| `/recap` | Say where the work stands and what comes next. Not while a turn runs | [Everyday use](everyday-use.md#catch-up-after-a-break) |
| `/model` | Switch the active model | [Connect a model](connecting-models.md#choose-a-model) |
| `/fast`, `/ultrafast`, … | Answer faster for more: switch to that speed tier, or back to standard. Listed only when the active model offers the tier | [Connect a model](connecting-models.md#use-a-faster-speed-tier) |
| `/effort` | Choose the thinking effort | [Connect a model](connecting-models.md#set-how-hard-it-thinks) |
| `/persistent` | Keep the model on a long-running task until it's done, or stop doing so. Listed only when the active model has the mode | [Connect a model](connecting-models.md#keep-it-on-a-long-running-task) |
| `/fork` | Continue in a copy of the current chat; the original stays in `/resume` as it was. Not while a turn runs | [Sessions](saving-and-resuming.md#fork-a-conversation) |
| `/worktree` | Work in a separate git worktree of this repository: continue this conversation or start a new one in a new checkout, or switch to or remove one. Not while a turn, a background shell, an MCP task or an agent runs | [Sessions](saving-and-resuming.md#work-in-a-separate-worktree) |
| `/cd` | Move to another directory and bring the conversation along: `/cd ~/dev/api`, `/cd ../web`. `/cd` alone goes home, and `/cd -` goes back. Not while a turn, a background shell, an MCP task or an agent runs | [Sessions](saving-and-resuming.md#move-to-another-directory) |
| `/diff` | Review Git changes | [Everyday use](everyday-use.md#review-and-share-the-work) |
| `/goal` | Show the current goal. Add an objective to start work or use `clear`, `edit`, `pause` or `resume` | [Everyday use](everyday-use.md#set-a-goal) |
| `/login` | Sign in, add an API key, or connect a local model | [Connect a model](connecting-models.md) |
| `/logout` | Remove a saved API key or OAuth sign-in | [Sign out](connecting-models.md#change-or-remove-a-sign-in) |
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
| `/quit` | Exit the app | |
| `/server:prompt` | Run a prompt one of your MCP servers offers, tagged `[MCP]` in the list. Not while a turn runs | [MCP servers](using-mcp-servers.md#run-a-servers-prompts) |
| `/server:skill` | Run a skill one of your MCP servers offers, tagged `[MCP skill]` in the list | [MCP servers](using-mcp-servers.md#use-a-servers-skills) |

## Keys in the composer

| Key | What it does |
| --- | --- |
| **Enter** | Send. While a turn runs, hand the message to the running turn |
| **Tab** | On an empty composer, take the dim message suggested there ([more](everyday-use.md#take-the-suggested-message)). While a turn runs, queue the message as the next turn |
| **Shift+Enter**, **Alt+Enter**, **Ctrl+J** | New line |
| **↑** / **↓** (**Ctrl+P** / **Ctrl+N**) | On an empty composer, earlier and later messages; in a draft of several lines, move between lines; while a list is open under the composer, move through it |
| **Ctrl+R** | Search earlier messages |
| **←** / **→** (**Ctrl+B** / **Ctrl+F**) | Move one character. Ctrl+B moves left only when nothing can go to the background |
| **Alt+B** / **Alt+F**, **Ctrl+←** / **Ctrl+→** | Move one word |
| **Home** / **End**, **Ctrl+A** / **Ctrl+E** | Start or end of the line |
| **Backspace** (**Ctrl+H**), **Delete** | Delete a character. A paste or image placeholder goes as a whole |
| **Ctrl+W** | Delete back to the previous space |
| **Alt+Backspace**, **Ctrl+Backspace** | Delete the previous word |
| **Alt+D**, **Ctrl+Delete** | Delete the next word |
| **Ctrl+U** / **Ctrl+K** | Delete to the start or end of the line |
| **Ctrl+V** (**Alt+V**, **Ctrl+Alt+V**) | Paste an image from the clipboard |
| **Ctrl+C** | Clear the draft. With an empty composer, interrupt a running goal or otherwise quit |
| `?` | On an empty composer, show the shortcuts |
| `/` | At the start of an empty composer, open the command palette, which lists your skills too |
| `@` | Pick a file path, or a resource of an MCP server |
| `$` | Mention a skill |
| `!` | As the first character, run the line as a shell command |

## Typing a path after `/cd`

The directories the path can go on to are listed under the box
([more](saving-and-resuming.md#move-to-another-directory)):

| Key | What it does |
| --- | --- |
| **↑/↓**, **Ctrl+P**/**Ctrl+N** | Pick one |
| **Tab** | Write in the one you picked, or the first, and list what is in it |
| **Enter** | Go to the one you picked, or where the path says |
| **Esc** | Put the list away until you type again, and call off a move still waiting for its directory |

## Keys anywhere in the conversation

| Key | What it does |
| --- | --- |
| **Ctrl+O** | Open the full transcript |
| **Ctrl+D** | Show the context sent to the model |
| **Ctrl+T** | Cycle the model's thinking level |
| **Shift+Tab** | Cycle the permission mode: `manual` → `edit` → `auto` → `master` |
| **Ctrl+B** | Move the running command, or the running group of subagents, to the background. End a wait in [persistent mode](connecting-models.md#keep-it-on-a-long-running-task) |
| **↓** | On an empty composer, highlight the background shells and MCP tasks in the footer, then the agents; **Enter** opens them |
| **Alt+↑** | On an empty composer, pull the last queued message back to edit |
| **Esc** | Interrupt the running turn; see below for the rest |

**Esc** does the first of these that applies:

1. Closes an open `?`, `/`, `@` or `$` list.
2. Leaves shell mode, on an empty `!` line.
3. Returns from a subagent's view to the main conversation, on an empty
   composer.
4. Interrupts the running turn, or stops a `/recap` being written or a `/cd`
   under way.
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
| **Enter** | Rewind to the highlighted message |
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
| **2** | Yes, and don't ask again for commands like it in this directory. On a file change, switch to `edit` mode. On a skill an MCP server offers, until its files change |
| **3** | No: the agent is told to stop and wait for you. In a prompt with only two answers, No is **2** |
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

## Questions from an MCP server

| Key | What it does |
| --- | --- |
| **↑** / **↓** | Move between the rows |
| **Enter** | Pick the row, or go on from what you typed |
| **1**–**9** | Choose a numbered row |
| **Space** | Turn a choice on or off, where you may pick several |
| **Tab** / **Shift+Tab**, **←** / **→** | Next or previous field |
| **c** | Copy the address of a page you are asked to visit |
| **Esc**, **Ctrl+C** | Put the question away without an answer |
| **Ctrl+O**, **Ctrl+D** | Look at the transcript or the context before you answer |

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
| `/settings` | **←/→** move the highlighted setting along its values, **Enter** or **Space** goes on to the next one |
| `/skills` | **Enter** or **Space** turns the highlighted skill on or off for this directory |
| `/effort` | **←/→** move the slider, **d** goes back to the model's default |
| `/usage` | **r** refreshes, **c** copies the link to the provider's usage page |
| `/secrets` | **n** adds, **c** copies the placeholder, **d** twice deletes, **Esc** after the first keeps it |
| `/export` | **1** copies, **2** saves to a file |
| `/login` | A digit picks its numbered row; **Esc** steps back one screen; **c** copies a sign-in's link or code |
| `/logout` | **1** returns to the list, **2** confirms sign-out |
| `/archive` | **1** keeps the conversation, **2** archives it |
| `/worktree` | A digit picks its numbered row; **Esc** steps back one screen, and cancels a worktree being made |

## A conversation open in another app

A conversation another Alter Zero has open is shown read-only, with the
*This conversation is open in another app* notice in the composer's place
([more](saving-and-resuming.md#a-conversation-open-in-another-terminal)):

| Key | What it does |
| --- | --- |
| **r** | Try again: the conversation opens here once it's closed in the other terminal |
| **f** | Fork it into a new conversation of your own |
| **n** | Start a new, empty conversation instead, as `/clear` does |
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
the list. With no shell running there is no count, and the list doesn't open.
The highlight stays on the shell you chose when another one starts or finishes.
The [long-running jobs](using-mcp-servers.md#long-running-jobs) of MCP servers are
counted and listed with the shells, and take the same keys.

| Where | Keys |
| --- | --- |
| The shell list | **↑/↓** choose, **Enter** shows the output, **x** stops the shell, **Esc** closes. **Enter** on **Earlier in this session** lists the finished shells |
| The finished shells | **↑/↓** choose, **Enter** shows the output, **←** back to the shell list, **Esc** closes |
| A shell's output | **←** back to its list, **x** stops it, **Esc**, **Enter** or **Space** closes |
| The agent list (**↓** again) | **↑/↓** choose, **Enter** opens the agent's view, **x** stops a running agent or clears a finished one, **Esc** closes |
| An agent's view | **Enter** sends the agent a message, **Tab** queues one, **Alt+↑** takes the last one back, **Esc** returns to the main conversation |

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
- `az update` installs the newest release on Linux, macOS and Windows. See [Update Alter Zero](updating.md).
- `alter-zero -p` answers one prompt with no screen, for a script or a CI job:
  [Scripting and CI](scripting-and-ci.md).

Settings you can pass as environment variables are listed in
[Configure Alter Zero](configuration.md#environment-variables).
