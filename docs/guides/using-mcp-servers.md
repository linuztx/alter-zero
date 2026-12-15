# MCP servers

MCP (Model Context Protocol) servers give the agent tools beyond its own, such
as searching documentation, querying a database or working with an issue
tracker. Alter Zero connects to a server as a program it starts on your machine
(stdio), or to a remote one over HTTP or SSE, including remote servers you sign
in to with OAuth.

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

Servers are read when Alter Zero starts, so restart it to connect a server you
just added. They're yours, in `~/.alter-zero/mcp.json`, and available in every
project.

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
| `⚠ awaiting review` | Choose **Review** to decide on this project or plugin server in the original terminal |
| `◯ off` | MCP is turned off for this session |

Choose a server to see its details (the command or URL, where it's
configured, its tools) and the actions that fit its state: **View tools**,
**Authenticate**, **Re-authenticate**, **Clear authentication**, **Reconnect**,
**Review**, and **Disable** or **Enable**. Disabling a server is remembered
for the current directory. **Esc** goes back a page; **Ctrl+C** cancels a
requested review or closes the menu. Reviewing a server while MCP is off
won't turn MCP on.

Disabling a project or plugin server also disconnects it in other chats
running in this instance. Turning off a plugin in `/plugins` disconnects
all its servers. If a plugin changes a server while you're reviewing it,
you'll see the new entry for a separate decision in the original terminal.
If a server changes, disappears or is disabled while you sign in, `/mcp`
cancels the sign-in and clears the form. Disabling a server stops queued
tool calls, tool retries and attempts to reconnect after an authentication
error. It can't recall requests already in flight. If a plugin replaces a
server while you're approving a tool call, the approval doesn't send the
call to its replacement.

For a server still disabled by an older per-directory setting, choose
**Enable** in `/mcp` to clear that setting. Approving the review alone
leaves it off. If either `trust.json` or `mcp.json` fails to save, fix the
file and choose **Enable** again. The server stays off until both saves
succeed.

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

## How the agent uses MCP tools

Each tool is offered to the model as `mcp__<server>__<tool>` and shown to you as
`<Server> - <tool> (MCP)`. Subagents get the same tools.

| Mode | An MCP call |
| --- | --- |
| `manual`, `edit` | Asks first |
| `auto` | Goes to the reviewer, which lets lookups through and refuses calls that destroy data, post or send as you, or spend money |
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
`ToolSearch(<query>)`. It then calls them as usual: approval prompts and hooks
see the real tool. Subagents do the same with the tools their type allows.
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

A server has 30 seconds to start and list its tools, and each tool call has 120
seconds. Change them with `ALTER_ZERO_MCP_STARTUP_TIMEOUT_MS` and
`ALTER_ZERO_MCP_TOOL_TIMEOUT_MS`, in milliseconds.

## When a server doesn't work

- **It isn't listed.** Check the file is one of the three above, then restart:
  the files are read at startup. A mistake in a file shows as a red message at
  startup, starting `MCP config:`.
- **`✘ failed`.** Open its page in `/mcp` and read the `Error:` line. Common
  causes are a program that isn't installed
  (`could not start … (is it installed and on PATH?)`), an environment variable
  that isn't set, or the server refusing the connection. A program's own error
  output is included. Fix the cause, then choose **Reconnect**.
- **A tool is missing.** The server's page lists any tool it set aside under
  `Not offered to the model:`, with the reason.
- **In `alter-zero -p` runs**, servers that fail or need a sign-in are reported
  on stderr and the run goes on without them.

Alter Zero uses MCP tools. It doesn't support MCP resources, prompts, sampling,
elicitation or roots, or the WebSocket transport.

## Related

- [Permissions and safety](permissions-and-safety.md): the startup review and
  how tool calls are approved.
- [Plugins](using-plugins.md): servers that arrive with a plugin.
- [docs/extensions/mcp.md](../extensions/mcp.md): how the MCP support is built.
