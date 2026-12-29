# MCP servers

MCP (Model Context Protocol) servers give the agent tools beyond its own, such
as searching documentation, querying a database or working with an issue
tracker. Some also offer [prompts](#run-a-servers-prompts), which become slash
commands, [things to read](#point-the-agent-at-a-servers-resources) and
[skills](#use-a-servers-skills), and some can
[ask you something](#answer-a-servers-question) or
[run long jobs](#long-running-jobs). Alter Zero connects to a server as a program
it starts on your machine (stdio), or to a remote one over HTTP or SSE,
including remote servers you sign in to with OAuth.

## Add a server

The quickest way is `az mcp add`, run from your shell:

```bash
# A remote server, by URL
az mcp add deepwiki --url https://mcp.deepwiki.com/mcp

# A program Alter Zero starts, with an environment variable
az mcp add everything -e API_KEY=xxx -- npx -y @modelcontextprotocol/server-everything
```

Each prints what it added and where it saved it:

```text
Added stdio MCP server "everything" (npx -y @modelcontextprotocol/server-everything)
File: /home/you/.alter-zero/mcp.json
```

The `npx` example is for Unix. On native Windows, MCP stdio starts an `.exe`
directly, not `npx.cmd` or another batch launcher. Use an installed server's
native executable, or pass its script to `node.exe` as an argument. Remote
servers work the same way on both platforms.

You can also ask the agent to run either command for you. Your servers live
in `~/.alter-zero/mcp.json` and are available in every project.

### Use a new server in the same session

Send your next message or open `/mcp`. Alter Zero checks your personal file
and asks before starting a new or changed server. Check the command or URL,
then press **Space** to select each server you trust and **Enter** to
enable the selection. This disables the remaining servers on the page
for this directory.

Nothing starts selected. Pressing **Enter** again right after sending
your message leaves the review open. **Esc** disables all listed servers
for this directory. **Ctrl+C** closes the review without answering, so
you'll see it again on your next message or in `/mcp`.

You can ask to use the server in that next message. Alter Zero holds the
request while you decide and the server connects. If it needs a login or
fails to start, the turn continues without it. Check `/mcp` for details.
Removing a server takes effect at the same checks. A turn already running
keeps its tool list.

The review protects a running session because a file edit can start a
program or send credentials to a URL. At launch, personal entries still
start automatically unless disabled. Remove any entry you don't trust
with `az mcp remove <name>` before using it in another directory. Changes
to a **project** file still need a restart and startup review.

### Use Keenable for web search

The [`web-search` skill](using-skills.md) already searches with Keenable, with no
key. To use the same service as native MCP tools instead, run:

```bash
az mcp add keenable --url https://api.keenable.ai/mcp --transport http
```

No key or sign-in is needed. Open `/mcp`, enable `keenable` and check that
it connects. The skill then uses its search and page-read tools
instead of its script, as it does for a connected Exa, Parallel or Tavily
server; these go through your ordinary MCP permissions and don't need Python.

### Edit the file directly

`~/.alter-zero/mcp.json` uses the same `mcpServers` layout as Claude Code, so a
file written for it works unchanged:

```json
{
  "mcpServers": {
    "everything": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-everything"],
      "env": { "API_KEY": "${MY_API_KEY}" }
    },
    "deepwiki": {
      "type": "http",
      "url": "https://mcp.deepwiki.com/mcp"
    },
    "legacy": {
      "type": "sse",
      "url": "https://example.com/sse",
      "headers": { "Authorization": "Bearer ${EXAMPLE_TOKEN}" }
    }
  }
}
```

| Key | For | Meaning |
| --- | --- | --- |
| `command`, `args` | A program to start | The program and its arguments |
| `env` | A program | Environment variables added for it |
| `cwd` | A program | The directory it starts in; the default is the session's working directory |
| `url` | A remote server | Its address |
| `headers` | A remote server | Headers sent with every request |
| `type` | Either | `stdio`, `http` or `sse`. Left out, an entry with a `command` is stdio, and one with only a `url` tries HTTP first and falls back to SSE |

`${NAME}` and `${NAME:-default}` are replaced by environment variables when the
server starts, in commands, arguments, `env` and `cwd`, and in URLs and header
values. That keeps tokens out of the file. A server whose variable isn't set
doesn't start, and `/mcp` shows why.

### Share servers with a project

A repository can carry its own servers in `.alter-zero/mcp.json`, or in a
Claude Code-style `.mcp.json`, at its root: the folder that holds `.git`. Since
a project's file can start programs, a new or changed project server never runs
until you've approved it in the review Alter Zero shows at startup
([what you're shown](permissions-and-safety.md#nothing-runs-on-its-own-unseen)).
A project's remote server is also never allowed to read your provider's API
keys from the environment.

When the same name appears in more than one place, the first one counts:
project servers you've enabled, then your own, then project servers still
waiting for your review.

## See and control your servers with `/mcp`

`/mcp` lists every server, grouped as **Project**, **User** and **Plugin**,
with its status:

| Status | Meaning |
| --- | --- |
| `✔ connected` | Working; the row also says how many tools it offers |
| `◯ connecting…` | Still starting up |
| `△ needs authentication` | Waiting for you to sign in |
| `✘ failed` | Couldn't connect; its page says why |
| `◯ disabled` | Turned off by you |
| `⚠ awaiting review` | A server waiting for a decision in the review |
| `◯ off` | MCP is turned off for this session |

Choose a server to see its details (the command or URL, where it's
configured) and the actions that fit its state: **View tools**, **View
resources**, **View prompts**, **View skills**, **Authenticate**,
**Re-authenticate**, **Clear authentication**, **Reconnect**, and **Disable** or
**Enable**. Disabling a server is remembered for the current directory. **Esc**
goes back a page; **Ctrl+C** closes the menu.

A connected server's page counts what it offers on one row:

```text
  Capabilities:     327 tools · 1 resource · 13 prompts · 1 skill
```

`tasks` at the end of it means that the server can take on
[long-running jobs](#long-running-jobs).

If the list changes, `/mcp` keeps the same server highlighted. If the
server you're viewing disappears or its configuration changes, you return
to the list and any sign-in form closes. Check the new details before
starting sign-in again.

`/mcp` can't remove a server. Use `az mcp remove <name>`, or delete it
from the file.

## Sign in to a remote server

A server that needs an account shows `△ needs authentication`. Choose
**Authenticate** on its page in `/mcp`:

1. Alter Zero shows a sign-in link. It doesn't open a browser itself: click the
   link, or press **c** to copy it.
2. Sign in and approve access in your browser. It returns to a local page that
   says `Authorization received`.
3. Back in Alter Zero, the server connects and a message says
   `Authenticated with <server>`.

If the browser can't reach the page it's sent back to, as happens when Alter
Zero runs on another machine, copy the address from the browser's address bar
and paste it into the `URL >` field on the sign-in page. That finishes the
sign-in too.

Tokens are kept in `~/.alter-zero/mcp-auth.json`, readable only by you, and
renewed automatically. When a server stops accepting them, it goes back to
`△ needs authentication`. **Clear authentication** forgets a sign-in.

Some providers, Google's MCP servers among them, don't register apps on their
own and need an OAuth client you create with them. **Authenticate** then asks
for its client ID, an optional secret and the callback port. From the command
line, the same goes in with `--client-id`, `--client-secret` and
`--callback-port`.

## Run a server's prompts

A prompt is a ready-made request a server offers: ask for a code review its
way, load a product's usage guide, get help with the server itself. Each one
from a connected server is a slash command, `/server:prompt`. Typing `/` lists
them under the built-in commands and your skills, each tagged `[MCP]`. With the
`everything` server added as above:

```text
❯ /everything
────────────────────────────────────────────────────────────────
→ /everything:simple-prompt       [MCP] A prompt with no argume…
  /everything:args-prompt         [MCP] A prompt with two argum…
  /everything:completable-prompt  [MCP] First argument choice n…
  /everything:resource-prompt     [MCP] A prompt that includes…
  (1/4)
```

Type the start of the server's name, or of the prompt's own: `/args` finds
the second one too. **Enter** runs it. The model gets your command and the
server's text, and the conversation shows the text as one line:

```text
❯ /everything:simple-prompt

Loaded prompt · 1 line (ctrl+o to expand)
```

**Ctrl+O** shows the whole text. Read it when you don't know the server: it
wrote those instructions, not you. Permissions apply to what the agent does
with them as they do to any request.

### Give a prompt its arguments

A prompt that needs something from you is written into the composer instead of
sent, and a list under it names what it takes:

```text
❯ /everything:args-prompt Paris
────────────────────────────────────────────────────────────────
→ city   required · Name of the city
  state  optional
  (1/2)
```

Type the values in that order, separated by spaces, then press **Enter**.
**Tab** on a prompt in the list writes it in the same way, to fill in optional
arguments.

**↑** and **↓** go from one argument to the next. One that isn't next in order
has its name written for you, and you type its value after it:

```text
❯ /everything:args-prompt state=
────────────────────────────────────────────────────────────────
  city   required · Name of the city
→ state  optional
  (2/2)
```

- The last argument takes the rest of the line, so a sentence needs no quotes.
- Put quotes around an earlier value with spaces: `"New York" NY`.
- Give a value by name to skip others or change the order: `state=NY`.

### When a prompt doesn't run

The command stays in the composer, and the reason shows above it:

- `Missing argument: city`: add the value and press **Enter** again.
- `Missing value: state`: type the value after `state=`, or press **↑** to go
  back and leave that argument out.
- `vercel needs authentication — /mcp`: sign in to the server first. A server
  that is still connecting, failed or turned off says so the same way.
- `… is disabled while a task is in progress`: wait for the turn to end, or
  press **Esc** to stop it.

If the server refuses, a red `Failed to load /server:prompt:` line gives its
reason. **Esc** while `Loading prompt from …` shows cancels it. Either way you
get the command back to edit.

Prompts run in the main conversation. They aren't available in a subagent's
view, or as the message of `az -p`, which is sent as you wrote it.

## Point the agent at a server's resources

A resource is something a server has to read, such as a page, a log or a table's
layout. The agent looks for them and reads them itself when a task calls for it,
which shows as `Read 1 resource`. To point it at one, type `@` and part of its
name. The servers' resources are listed under your files:

```text
❯ Is @read
────────────────────────────────────────────────────────────────
→ README.md                                   File
  Read me     docs:lib://readme               MCP
  (2/2)
```

**Enter** writes it into your message, and the agent reads it if it needs to.
Reading what a server lists, or links to in a result, asks for no approval.
**View resources** in `/mcp` shows the list. For any other address the agent asks
you first, since it may have made the address up, and whatever is in it goes to
the server:

```text
 Tool use

   Docs - resources/read(uri: "lib://logs/monday") (MCP)
   The server hasn't listed this resource.

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and don't ask again for Docs - resources/read commands in ~/code/app
   3. No
```

The [permission mode](#how-the-agent-uses-mcp-tools) answers this as it does a
call to one of the server's tools.

## Use a server's skills

A skill is a set of instructions for a piece of work, with the files it needs. A
connected server's skills work like [your own](using-skills.md): they are in the
`/` list, tagged `[MCP skill]`, and `/docs:release-notes` runs one.

The agent can load one too when it fits the task, and asks you first, unless you
work in `master` mode:

```text
 Load skill

   docs:release-notes
   From the MCP server docs · 4 files, 895 bytes
   Write release notes from the commits since the last tag

 Its instructions are the server's, and may have commands run on this machine

 Do you want to load docs:release-notes?
 ❯ 1. Yes
   2. Yes, and don't ask again until its files change
   3. No
```

Say yes if you trust the server with this work: the agent follows a skill's text
as it follows your own instructions. What it does on the way, such as running a
command, is approved as usual. While a server's skill is loaded, you're also
asked before the agent reads another server's resources.

A server may have skills it doesn't list. The agent asks before it looks one up,
as it does for [a resource](#point-the-agent-at-a-servers-resources), since the
address it wants to look at goes to the server.

Alter Zero checks each file against the list the server gave, so you get the
skill you said yes to. **View skills** in `/mcp` shows that list, and why a skill
can't be loaded when one can't. `/skills` turns one off. A skill can also come
without a list, when its server writes the files as they're asked for. Then you're
asked each time it's loaded, and before each of its files is read.

## Answer a server's question

Some tools need something from you while they run: a confirmation, a few details,
or a visit to a web page. The question takes the composer's place, with the
server's name in its title:

```text
 MCP server "docs" asks for your approval · approve_deploy

 Deploy 2.4.1 to production?

 ❯ 1. Accept
   2. Decline

 Enter to select · ↑/↓ to navigate · Esc to cancel
```

- **Enter** picks or confirms, and **Tab** goes from one field to the next. With
  several fields you see all your answers once more before they are sent.
- **Several values in one field** have commas between them. Put quotes around one
  that has a comma in it: `"Smith, Jane", Bob`.
- **Decline** tells the server no. **Esc** puts the question away without an
  answer. The tool then does what it does without one.
- **For a web page**, you get its address. Alter Zero never opens it: check whose
  it is, click it or press **c** to copy it, do what the page asks there, then
  choose **I've finished there**.
- Don't type a password or an API key into one of these forms. Servers are
  supposed to ask for those on a web page of their own.

What you type goes to the server and nowhere else. The model and the
conversation only get to know that you answered: `User accepted “Deploy 2.4.1 to
production?”`. If a [job in the background](#long-running-jobs) asked, that line
comes with the notice that the job is over.

In an `az -p` run nobody can answer, so the agent is told that and goes on without
it.

## Long-running jobs

Some servers can run a long job, such as a render or a report, while you go on
working. The job goes to the background at once, and the conversation goes on:

```text
● Studio - render (MCP)(scene: "intro", quality: "4k")
  ⎿  Running in the background (↓ to manage)
```

- The footer counts them (`· 1 MCP task`). **↓** lists them, **Enter** shows what
  the server says about one, and **x** stops it.
- When a job is over, the agent gets its result and goes on by itself. If it
  can't go on without the result, it waits for the job. **Ctrl+B** ends the wait,
  and the job goes on.
- A remote server goes on with a job when you quit. Resume the conversation, and
  Alter Zero asks after it again. A server that Alter Zero starts itself (one with
  a `command`) stops when you quit, and its jobs usually stop with it. When you
  resume, such a job `has an unknown outcome`, and the agent is told.
- `/clear` and `/archive` stop the conversation's jobs.
- One server can have 32 jobs running. After that, the agent has to wait for one
  to finish, or stop one, before it uses that server's tools again.
- An `az -p` run waits until its jobs are done, and so does a subagent.

Whether a call becomes such a job is up to the server.

## How the agent uses MCP tools

Each tool is offered to the model as `mcp__<server>__<tool>` and shown to you as
`<Server> - <tool> (MCP)`. Subagents get the same tools.

| Mode | An MCP call |
| --- | --- |
| `manual`, `edit` | Asks first |
| `auto` | Goes to the reviewer, which lets lookups through, and calls that destroy data, post or send as you, or spend money only when you asked for them |
| `master` | Runs |

**Yes, and don't ask again** on the prompt allows that one tool in the current
directory. Calls fold into the conversation's tool group as they run, such as
`Called Deepwiki 2 times`; **Ctrl+O** shows each call in full.

### When your servers have many tools

Every tool's description rides in every request, so servers with a hundred
tools can cost more than the conversation itself. When the descriptions add
up to more than 5% of the model's context window, or 10,000 tokens if that is
less, they stay out of the requests. The model sees each tool's name, grouped
by server, and loads the few a task needs with a search, shown as
`ToolSearch(<query>)` over how many it loaded: `Loaded 2 tools`. It then calls
them as usual: approval prompts and hooks see the real tool. A loaded tool
stays loaded for the rest of the conversation, so your next question about the
same thing needs no search; after a compaction the model loads again what it
still needs. Subagents do the same with the tools their type allows.
`/context` counts the names in its **MCP tools** row and marks each such
server `deferred`.

**Tool search** in `/settings` changes this for the directory: `on` leaves
every server's tools out until the agent searches, however few there are,
and `off` always sends them. `ALTER_ZERO_TOOL_SEARCH=on` (or `off`, or
`auto`) does the same for one run.

## Manage servers from the command line

`az mcp` edits your own `~/.alter-zero/mcp.json` (or the file
`ALTER_ZERO_MCP_FILE` names). It never touches project files, and it doesn't
connect to anything.

| Command | What it does |
| --- | --- |
| `az mcp add <name> --url <URL>` | Add a remote server. `--transport http` or `sse` pins the transport; `-H "Name: Value"` adds a header (repeatable) |
| `az mcp add <name> [-e KEY=VALUE]... -- <command> [args...]` | Add a program to start. `-e` sets an environment variable (repeatable) |
| `az mcp add-json <name> '<json>'` | Add an entry written as JSON, in the file's format |
| `az mcp list` | List your servers |
| `az mcp get <name>` | Show one server, with the values of its environment variables and headers hidden |
| `az mcp remove <name>` | Remove a server |

Everything after the command's first word belongs to the command, so
`mcp add docs npx -y pkg --port 4000` keeps `-y` and `--port`. Put `--` before
a command that starts with a dash. Adding a name that already exists is an
error rather than an overwrite.

The command exits with `0` on success, `1` when something failed (such as
`No MCP server named "x"`), and `2` for a mistake in the command line.

## Turn MCP off

- **MCP** in `/settings` disconnects every server for the session.
- `ALTER_ZERO_MCP=0` starts a run with MCP off.
- `ALTER_ZERO_PROJECT_CONFIG=0` ignores project files, servers and hooks alike.

## Timeouts

A server has 30 seconds to start and list its tools, and as long again for each of
its other lists. Each tool call has 120 seconds, and the time you take to answer a
server's question doesn't count. Change them with
`ALTER_ZERO_MCP_STARTUP_TIMEOUT_MS` and `ALTER_ZERO_MCP_TOOL_TIMEOUT_MS`, in
milliseconds.

## When a server doesn't work

- **It isn't listed.** Check the file location and open `/mcp` again.
  A red `MCP config:` message points to a file problem. Invalid JSON leaves
  the previous servers in place while you fix it. For project files,
  restart Alter Zero.
- **`✘ failed`.** Open its page in `/mcp` and read the `Error:` line. Common
  causes are a program that isn't installed
  (`could not start … (is it installed and on PATH?)`), an environment variable
  that isn't set, or the server refusing the connection. A program's own error
  output is included. Fix the cause, then choose **Reconnect**.
- **A tool is missing.** The server's page lists any tool it set aside under
  `Not offered to the model:`, with the reason. One that `only runs as an
  experimental task of the 2025-11-25 protocol` needs a newer version of its
  server. `npx` picks an old version by itself when your Node.js is too old for the
  newest. Add `@latest` to the package's name, as in
  `@modelcontextprotocol/server-everything@latest`, or update Node.js.
- **In `alter-zero -p` runs**, servers that fail or need a sign-in are reported
  on stderr and the run goes on without them.

- **A prompt or a skill is missing from `/`.** Only a connected server's are
  listed. Its page in `/mcp` counts them under `Capabilities:`, or says why they
  couldn't be loaded. If one of your own skills or a plugin's has the same name,
  `/` lists that one instead.

Alter Zero speaks the 2026-07-28 revision of MCP and the earlier ones. It uses a
server's tools, prompts, resources, skills and tasks, and answers its questions
(elicitation). It doesn't support sampling or roots, or the WebSocket transport.

## Related

- [Permissions and safety](permissions-and-safety.md): the startup review and
  how tool calls are approved.
- [Plugins](using-plugins.md): servers that arrive with a plugin.
- [docs/extensions/mcp.md](../extensions/mcp.md): how the MCP support is built.
