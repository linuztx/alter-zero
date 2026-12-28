# MCP resources — what a server has to read

Beside its tools an MCP server can have **resources**: files, records, logs,
whatever it holds that is there to be *read* rather than run, each under a URI
of its own (`file:///repo/README.md`, `postgres://orders/schema`). The app
fetches every connected server's list of them, and three things read from it:

- the **model**, with two tools, `listmcpresources` and `readmcpresource`;
- the **user**, who names one in a message as they would a file,
  `@docs:lib://readme`;
- `/mcp`, whose server page counts them and lists them.

```
❯ Is @docs:lib://readme still right about the ports?

  Read 1 resource (ctrl+o to expand)

● Not quite: it says 8080, and the config has 9090.
```

## The lists

`resources/list` and `resources/templates/list` are read once a server is
connected, if its capabilities name `resources`, beside its prompts and its
skills and never in the way of its tools (`Catalog`,
`src/llm/mcp/manager/catalogs.rs`; `docs/extensions/mcp.md` *Requests beside
each other*). A **template** is a URI with holes in it,
`logs://{service}/{day}`: nothing to read itself, but the model can fill one
in, so it is told of them.

- **A list is kept current.** A server that says it announces its changes
  (`resources.listChanged`) is asked to, and its list is read again when it
  does. The one word covers the templates and the server's skills too: neither
  has one of its own.
- **One that announces nothing is read again when the model asks for the list**
  (`McpManager::reread_resources`). It would otherwise be as old as the
  connection, and what the model wants to see there may be what it has just
  made.
- **A list that can't be read** keeps what was known before, and says why it
  couldn't be, in `/mcp` and to the model.
- **An MCP App's page is left out** of every list, `ui://…` and whatever is
  typed `text/html;profile=mcp-app`: it is markup for a window this app doesn't
  have. Reading one by its URI still works, with the user's yes.

`/mcp`'s server page counts them (`Capabilities:     327 tools · 1 resource ·
13 prompts · 1 skill`) and opens the list under `View resources`, with the
templates below it. A resource's own page says what the server says about it:
its URI, name, type, size and description.

## The model's two tools

| tool | on screen | what it does |
| --- | --- | --- |
| `listmcpresources` | `ListMcpResources` | every server's, or one `server`'s, or those with `query` in their URI, name or description |
| `readmcpresource` | `ReadMcpResource` | one, by `server` and `uri`; of a directory, what it holds |

They are offered while a connected server says it has resources, or skills,
whose files are served the same way. By its *word*, not by its list: a server
may keep no list of what it serves, and a turn's tools are settled before a
list is in. They stay loaded when schemas defer (`docs/tools/tool-search.md`): no
other call leads to them, and at 193 tokens for the two there is little to save.

- **Reading what a server named asks nothing**, as `read` doesn't: the server was
  enabled by the user, and reading is what a resource is for. Any other address
  asks first (*Reading what isn't listed*), and so does a read that a skill from
  *another* server may have asked for (`docs/extensions/mcp-skills.md` *What a
  skill may reach*).
- **The list is grouped by server**, a line per resource: its URI, what it is
  called, the start of its description, its type and size. It stops on a whole
  line at the tools' cap and says how many it left out and that `query` narrows
  it down: cut like other output, it would only look complete. A server whose
  list couldn't be read has a line saying why.
- **A server's name is matched whatever its case.** A name that is none, or a
  server that has nothing to read, is answered with those that have.
- **What a read brings back** is its text, cut at the tools' cap; a picture
  joins the conversation as an attachment, like the `read` tool's
  (`docs/rendering/images.md`), and any other bytes are named by type and size,
  not poured into the context. Several parts are each headed by their URI.
- **A directory is no file.** A server that lists what is in one does so under
  a method of its own, `resources/directory/read`, and only one that declares
  `directoryRead` may be asked. It is asked first where the server's list calls
  the URI a directory (`inode/directory`), and otherwise when reading it was
  refused, by the address without the slash it may end on, as the extension writes
  one. A listed address is asked for as it is, since `file:///` is none without its
  slashes. It answers in pages, as many and as large as it likes, so each is made
  into its lines as it comes (`mcp::DirectoryList`), and no more are asked for once
  the answer is full, or after 20. The model is told when there is more.
- **A server may want something first** — an answer from the user
  (`docs/extensions/mcp-elicitation.md`) — here as in a call.

Subagents have both tools where their type allows them. The read-only
`explore` does.

## Reading what isn't listed

A URI is sent to the server as the model wrote it. One the server named says
nothing it didn't know. One the model made up, or a template it filled in, can
carry whatever the model put in it, such as a line of a file it just read. So
that one is put to the user first, in the prompt a tool of the server's has:

```
 Tool use

   Docs - resources/read(uri: "lib://logs/monday") (MCP)
   The server hasn't listed this resource.

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and don't ask again for Docs - resources/read commands in ~/repo
   3. No
```

- **Named by the server** is what is in its resource list, a file or directory of
  a skill in its skill list, an address in its instructions (`mcp::writes_uri`),
  and what its results linked to: a `resource_link` or a file sent along in what a
  tool, a prompt or a task gave back, a part of what was read, an entry of a
  directory (`mcp::linked_uris`). An address that is only *written* in a result's
  text is none, since the text may repeat what the model sent. The 512 newest
  links are kept, for as long as the connection lasts.
- **In the server's spelling.** `skill://pdf/references#…` leads where
  `skill://pdf/references` does and says more, so it isn't the address the server
  named (`McpSkillInfo::names`). A file of a listed skill may be written in any: it
  is read under the address in the list.
- **A secret in an address** (`docs/slash-commands/secrets.md`) is hidden from
  the model, which writes `<secret:NAME>` in its place. What counts is where the
  read goes, the value put in, so a listed address is a listed one. The prompt
  and the `@` list show the placeholder.
- **The files of a loaded skill** are covered by the yes to it, where it lists
  them (`docs/extensions/mcp-skills.md` *What a skill may reach*).
- **An old list is read again first.** Where the server doesn't say when its list
  changes, or the list isn't in yet or failed to come, what the model wants may be
  there by now. The user is asked only when it still isn't.
- **A server that is gone** can't be asked for anything, and what it named is
  gone with it. The read is refused before it is tried, since the server may be
  back a moment later.
- **It is answered like a tool's call** (`docs/tools/permissions.md`): `manual` and
  `edit` ask, `auto` has the reviewer look at the address, `master` lets it
  through, and a run with nobody to ask refuses it unless a rule allows it.
- **"Don't ask again" is for the server**, in this directory. The rule is
  `mcp__docs__resources/read`, which no tool can be called: a tool's name keeps no
  `/` (`mcp::resource_read_name`).

The address of a skill that no list has goes to a server the same way, and is put
to the user the same way (`docs/extensions/mcp-skills.md` *Who is asked, and
when*).

## Naming one in a message

`@` lists the servers' resources under the workspace's files, in the same band
(`docs/input/file-search.md`):

```
❯ Is @read
──────────────────────────────────────────────────
→ README.md                                   File
  readme.rs   src/project_doc                 File
  Read me     docs:lib://readme               MCP
  (3/3)
```

Enter puts `@docs:lib://readme` in the message: the server's name, a colon and
the URI, in quotes when there is a space in it. Nothing is read then. The
message goes as it is typed, and the model reads the resource if it needs to:
the tool's own schema says what `@server:uri` means.

- **Files first.** The walk's matches keep their places and the resources come
  under them, the closest match first; they are in only once the walk has
  answered, so no row moves under the highlight.
- **The query is matched against `server:uri` and against what the resource is
  called**, whichever is closer.
- **A resource leaves the band with its server.** One a message already names
  stays as text, and the read says that the server isn't connected.

Claude Code spells the mention the same way. It reads the resource as the
message is sent and attaches it; here the model decides, as it does for a file.

## In the transcript

A read and a listing are quiet, like the file tools: they fold into the turn's
collapsed group as `Read 2 resources` and `Listed MCP resources`
(`docs/tools/tool-groups.md`), and with **Verbose output** each has a cell,
`● ReadMcpResource(docs: lib://readme)`. A resource read twice in a group counts
once.

## Where it lives

`src/mcp/resources.rs` is the pure half: the lists' and the contents' parsing,
the text the model reads, the mention and its matching.
`src/llm/mcp/manager/resources.rs` has the two tools, the requests they make, and
what is asked about an address nobody listed (`ServerState::has_named`,
`unlisted`), which `SkillRun::settle` puts to the user. The mentions reach the
picker through `App::set_resource_mentions`, from `Session::sync_listings`,
wherever the prompts do.

## Testing

- `src/mcp/resources.rs`: the lists, the contents, the model's text and its cuts,
  the mention and what it matches.
- `src/llm/mcp/client.rs`, `src/llm/mcp/manager/{catalogs,resources}.rs`: scripted
  servers that page, refuse, change their list, serve directories and pictures, or
  keep no list.
- `src/app/tests/file_picker.rs`, `src/ui/tests/mcp_view.rs`, `tool_group.rs`: the
  band, the `/mcp` pages and the folded reads.
- `scripts/smoke.sh 216`: the running app over a stdio server that has one of
  everything: the `Capabilities:` row, the list, `@`, and a read by a stub model.

`cargo run --example mcp_probe -- <url>` prints what any server lists.
