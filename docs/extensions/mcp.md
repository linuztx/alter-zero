# MCP servers — the `/mcp` manager and the `mcp__server__tool` tools

Model Context Protocol support, Claude-Code style: the user declares MCP
servers in a config file, the session connects to each at startup, every
connected server's tools join the model's tool set under fully-qualified
`mcp__{server}__{tool}` names, and the `/mcp` command opens an inline manager
(the sixth composer-replacing picker) that walks servers → server detail →
tools → tool detail, with an OAuth authentication flow for remote servers
that need one. This page is the connection, the tools and the manager. What
else a server can do has a page each:

| | | page |
| --- | --- | --- |
| **prompts** | texts of the server's, as slash commands | `docs/extensions/mcp-prompts.md` |
| **resources** | what it has to read, for the model and behind `@` | `docs/extensions/mcp-resources.md` |
| **skills** | instructions for work with it | `docs/extensions/mcp-skills.md` |
| **tasks** | calls it goes on with when the turn has moved on | `docs/extensions/mcp-tasks.md` |
| **elicitation** | what it asks the user, in the middle of a call | `docs/extensions/mcp-elicitation.md` |

## Configuration

Two scopes over three files, first occurrence of a name winning (the Claude
Code precedence, minus the `local` scope we don't model):

- **Project**: `{project_root}/.alter-zero/mcp.json` first (the app-specific
  location, `docs/config/project-config.md`), then `{project_root}/.mcp.json` (the
  Claude-Code-compat convention, checked into the repo) — both at the
  nearest-`.git` root (the `AGENTS.md` walk-up,
  `project_doc::find_project_root`), so launching in `repo/src` still finds
  the repo's servers.
- **User**: `{config_home}/mcp.json` (`~/.alter-zero/mcp.json`) — personal
  servers, every project.

**A project server runs only once the user enables it**
(`docs/config/config-review.md`): a checked-in stdio entry is a process this app
would spawn at startup, so a new or changed project server waits for the
**startup review**, which asks — Claude Code's dialog — which of them to
enable. Until it is answered the server is *listed* in `/mcp` as
`⚠ awaiting review`, never launched; a declined one reads `◯ disabled` and
Enable there turns it on (Disable on a project server records the same
decision — in `trust.json`, never in the user file's disabled set). Neither
ever shadows the user's own same-named server. Each decision is pinned to
the server's whole entry, so an edited one is asked about again at the next
launch. This is the one behavioral change to the original two-scope design,
and it is deliberate: `.mcp.json` used to launch unasked, which is exactly
the clone-equals-code-execution hole the hooks doc refused to open.

Both files carry Claude Code's exact shape, so a `.mcp.json` written for it
loads here unchanged:

```json
{
  "mcpServers": {
    "deepwiki":  { "type": "http",  "url": "https://mcp.deepwiki.com/mcp" },
    "health-vietnam": { "type": "http", "url": "https://healthvietnam.com/mcp",
                        "headers": { "User-Agent": "alter-zero-mcp/1.0" } },
    "everything": { "type": "stdio", "command": "npx",
                    "args": ["-y", "@modelcontextprotocol/server-everything"],
                    "env": { "KEY": "value" } },
    "legacy":    { "type": "sse",   "url": "https://example.com/sse",
                   "headers": { "Authorization": "Bearer …" } }
  }
}
```

`type` is optional: an entry with `command` defaults to `stdio`; an entry
with only `url` defaults to `http` **with automatic fallback** — a
streamable-HTTP handshake that fails with a client error retries the same
URL as a legacy SSE server (the MCP spec's backwards-compatibility recipe),
so a bare `{"url": …}` works against any generation of server.
`streamable-http` and `streamableHttp` — other clients' spellings — read as
`http`; a `"type": "stdio"` entry without its `command` says that (it used
to read as an unsupported transport); and an empty, `touch`ed file is an
empty config rather than a red "not valid JSON" at every launch.

On **native Windows**, stdio runs an `.exe` with each configured argument
passed separately. A bare command is looked up on the server's `PATH`
(only absolute entries); if it has no extension, only `.exe` is tried.
An explicit relative executable path is resolved against the server's `cwd`.
Batch launchers (`.cmd` and `.bat`, including npm's `npx.cmd`) are not run
through a shell. Use the underlying executable, for example `node.exe` with
an installed server's JavaScript entry point in `args`. HTTP and SSE are
unchanged.

**`${VAR}` references are expanded** (`mcp::expand_config`) the way Claude
Code defined them for `.mcp.json`, so a project's file means the same to
both: `${NAME}` and `${NAME:-default}` in every value a launch reads — a
stdio server's `command`, `args` and `env` values, a remote server's `url`
and `headers` values — never in a name or key. A set variable is its value,
an empty one too (unlike POSIX `:-`, which treats empty as unset); an unset
one takes its default, taken as written; a bare `$NAME` is literal, and
there is no escape. A variable neither set nor defaulted keeps its server
from starting, `Failed` with the variable and where it is used named — a
literal `${GITHUB_TOKEN}` sent as a credential, or run as a command, is
never what was meant. The expansion is the manager's, once, from the
session's environment (`ServerState::resolved`), and it is what every
connect, restart and token-store lookup uses; the declared config — what
`/mcp`, `mcp get` and the startup review show, and what the review's
fingerprints are taken over — stays as written, so a secret kept in the
environment stays off the screen and a changed variable is not a changed
server. The review shows the reference itself, `${AWS_SECRET_ACCESS_KEY}`
in a URL included, which is the one place a project's file can ask for a
variable it shouldn't have — and for the variables most worth stealing it
doesn't get to ask: a **project's remote** server may not have the
session's own credentials (every provider's key variable,
`McpSources::protected_env`, filled at the boundary from the provider
table) expanded into its URL or headers (`mcp::resolve_config`); it fails
naming them, never their values. The user's own file is trusted with them,
and a project's *stdio* server inherits the environment anyway, so the
guard is exactly where a value would leave the machine.

## Protocol versions — the dual-era client

This client speaks the **modern `2026-07-28` revision** (stateless: no
`initialize` handshake, the protocol version + client capabilities riding
every request's `_meta`, `server/discover` the identity surface) *and* the
handshake-based **legacy revisions** (`2025-11-25` and earlier), detecting
each server's era with the spec's own recipe — see `mcp::protocol` and
`llm::mcp::client` below. Detection runs at **every** connect and the
revision it settles on is the server's own answer, never a remembered one
(the retired era cache is below); the revision shows as the detail page's
`Protocol:` row.

**What the app says it can do** is one list for both eras
(`mcp::client_capabilities`): elicitation, as a form and as a page to visit, and
the two extensions it speaks, `io.modelcontextprotocol/skills` and
`io.modelcontextprotocol/tasks`. A modern request carries it, a legacy server
hears it once with `initialize`. A server may only use what it was told, so what
is *not* there is never asked for: `sampling` (the server using the user's
model) and `roots`.

**Disabled state** lives per project in the **user** file — never in the
project file, which may be shared with a team:

```json
{ "mcpServers": { … },
  "projects": { "/abs/cwd": { "disabled": ["github"] } } }
```

— the `skills.json` pattern: an empty set drops the entry, a name not
installed here is kept (the same file serves a checkout elsewhere). A
toggle is a read-modify-write of **one name** over the file as it is now
(`record_disabled`, `McpManager::set_disabled`): the old writer stored the
session's whole set, erasing a toggle another session had made in the same
project, and fell back to `{}` over a file that didn't parse — one typo,
and every declared server was gone. A file that doesn't parse is now left
as it is, the toggle holding for the session under a red toast that says
so; a write that fails says so too. Every write of the file — this one and
the CLI's — goes through `llm::mcp::write_config_file`: a temp file beside
the target, synced and renamed into place (a crash mid-write used to leave
an empty file), the file's own permissions kept (owner-only for a new one,
since its headers and `env` can hold tokens), and a symlink followed to the
file it names, so a dotfiles manager's link stays a link.

The **user** file can be edited from the command line — `alter-zero mcp add
{name} --url {url}` (and `add-json`/`remove`/`get`/`list`), resolved before
the TUI boots like `--continue`/`--resume`; see `docs/cli/mcp-cli.md`.

### Changes to the personal file during a session

The interactive session checks the personal file when opening `/mcp` and
before a model turn. This covers a CLI command run by the agent as well as
an edit in another terminal. There is no idle watcher. The merge uses the
project files read at launch, the session's review decisions and the
currently loaded plugins. A broken document leaves the last working set
in place. An empty or deleted file removes the personal entries.

File edits can run without asking in `edit` and `auto`. Starting a new
program or sending headers to a different URL needs its own decision.
The existing server review therefore holds each new or changed personal
entry before it can connect. On a page with personal changes, every box
starts clear. Pressing Enter a second time after submitting a message
leaves the decision open. Space selects a server and Enter confirms the
selection. Approval covers the entry shown in the review. Declining
uses the same per-directory disable as `/mcp`.
Startup keeps its existing trust policy for personal files. A headless
run uses its startup snapshot because it has nobody to answer a review.

Unchanged servers keep their transports. Removing or replacing a server
withdraws its tools immediately, and a late connection result cannot
attach to another entry that reused the name. A submitted turn waits
for review and the first connection of approved entries, within the
startup budget. The terminal loop keeps servicing input. The backend and
the reminder are refreshed before that turn's first request, including
the deferred tool listing and server instructions. A failed server or
one that needs a login leaves the other tools available.

Env knobs: `ALTER_ZERO_MCP` (seeds the `/settings` **MCP** row for the run,
never saved — falsy starts the session with MCP off, *MCP off for the
session* below), `ALTER_ZERO_MCP_FILE` (replaces the
*user* file path; the project files are still discovered),
`ALTER_ZERO_PROJECT_CONFIG` (falsy = no project files at all — the project
layer's own kill switch, shared with hooks, and the smoke suite's
hermeticity mechanism; `docs/config/project-config.md`),
`ALTER_ZERO_MCP_STARTUP_TIMEOUT_MS` (per-server initialize + tools/list
budget, and that of each list read after them; default 30 000 — both
references' default),
`ALTER_ZERO_MCP_TOOL_TIMEOUT_MS` (per `tools/call`, default 120 000).

## MCP off for the session — the `/settings` **MCP** row

Disabling a server in `/mcp` is a decision about *that server*, kept per
project in the user file. The `/settings` **MCP** row is the switch above
them all — `true` until a directory turns it off, the **Hooks** posture
(`docs/config/settings.md`, `docs/config/per-directory-state.md`) — and turning it off never
touches a server's own switch. That is the point of it: a session that wants
no MCP right now must not have to disable five servers one by one, and then
remember which five to enable again.

Off means **off**, not hidden (`McpManager::set_active(false)`):

- Every connection is dropped — a stdio child stopped the way a `/mcp`
  Disable stops it, a connect still in flight superseded, a running sign-in
  cancelled.
- Nothing connects again, whoever asks. The startup kick, a Reconnect, an
  Enable, the review's approval and a dead server's automatic restart all
  land on `spawn_connect`, which refuses while MCP is off, so the guard sits
  in one place rather than at every caller. A sign-in is refused with the
  same reason.
- The model is offered no `mcp__*` tool and the reminder carries no server
  instructions: no server is `Connected`, so `tool_specs`, `instructions` and
  the fingerprint the boundary rebuilds on are all empty. A call from a turn
  that began with the tools offered is answered `MCP is off for this session
  — ask the user to turn it on in /settings` rather than the generic
  unknown-tool answer.
- Each server that would have connected reads `◯ off`
  (`McpServerStatus::Off`); one the user disabled stays `◯ disabled`, one
  the startup review is holding stays `⚠ awaiting review`.

On again (`set_active(true)`) is a fresh start, the startup kick's: every
`◯ off` server connects — one that had failed or wanted a sign-in is asked
again — and one that can never start (a `${VAR}` nobody set, a name that
collides with another) reports its reason again.

`/mcp` still opens while MCP is off, the `/hooks` and `/skills` menus' rule,
with a red `MCP is off for this session — turn it on in /settings` under the
list's count — read off the `/settings` row itself, never stored, and never
over an empty list, whose placeholder is the answer there. The rows browse,
and each server's own switch still moves: an `◯ off` server's page repeats
the note — its one action can't turn it back on, so the page says what
will — and offers only **Disable**, and **Enable** on a disabled one leaves
it `◯ off`, to connect once MCP is back on. No Reconnect and no sign-in,
since neither could do anything.

The row reads `unavailable` when no server is declared anywhere (the
**Skills** rule: nothing to connect). The startup review asks nothing about
a project's servers while MCP is off — nothing could run — and turning the
row on over servers that wait for it opens the review's servers page then,
the **Hooks** row's rule (`docs/config/config-review.md`). A config problem the
startup toast would have named is kept quiet while MCP is off and said when
the row turns MCP on.

`ALTER_ZERO_MCP` used to remove the manager outright, so `/mcp` could only
explain itself in a toast and a restart was the only way back. The manager
is built at every startup now — with the row off it launches nothing — so
`/settings` turns MCP on without one. `smoke.sh` Phase 152 drives the row
against a scripted stdio server that marks when it starts and when its stdin
closes, so the phase sees the process stop and come back, not only the rows.

## The module split

The rule everywhere else applies here: **`src/mcp/` is pure**, the I/O lives
in **`src/llm/mcp/`**.

- `mcp::config` — the file parse (`McpFile`, `McpServerConfig`:
  `Stdio { command, args, env }` / `Http { url, headers }` /
  `Sse { url, headers }`, the `type`-defaulting rules, the per-project
  disabled sets, scope labels). A server whose entry won't parse is reported
  by name (a red startup toast), never silence — the `SKILL.md` posture.
- `mcp::names` — the naming contract. `normalize_name` maps anything outside
  `[A-Za-z0-9_-]` to `_` (Claude Code's `normalizeNameForMCP`);
  `tool_wire_name(server, tool)` builds `mcp__{server}__{tool}`;
  `is_mcp_tool` is the `mcp__` prefix test (the `is_task_tool` shape);
  `parse_wire_name` splits it back (the server part never contains `__` —
  normalization collapses runs — so the split is unambiguous). A wire name
  is a **function name on every request**, and providers refuse the
  *whole* request over one bad name — OpenAI-shaped APIs cap names at 64
  characters (`MAX_WIRE_NAME_LEN`) and every API refuses a duplicate — so
  two more rules hold. A name over the cap keeps its server whole (cut only
  when it alone would leave the tool under eight characters), cuts the
  tool, and ends on `_` plus eight hex digits of the full name's SHA-256
  (`mcp__atlassian-confluence-cloud__confluence_search_usin_8124286d`); and
  `wire_names(server, tools)` — the **one** derivation the specs, the
  fingerprint, the permission prompt's description and the call routing
  all read, so no two can disagree — gives tools that normalize alike
  (`files.read`, `files_read`) or to nothing (`検索`) that same hashed shape
  keyed by the *raw* name, so each stays callable under a name that does
  not depend on the order the server lists them in. Both shapes are fixed
  points of `tool_wire_name`, which is what keeps the replay below exact.
  Two *servers* whose names normalize alike (`my.server`, `my_server`), or a
  name with nothing to normalize to, cannot be told apart that way —
  `server_name_problems` refuses the later of the pair with the reason,
  `✘ failed` in `/mcp`, and a Reconnect does not change that;
  `tool_display_name(server, tool)` is Claude Code's user-facing
  `{server} - {tool} (MCP)`, `tool_label`/`label_from_wire` is that name
  without the suffix (the permission prompt renders the arguments *between*
  the two, and names the label in its rule), `batch_label` is the aggregated
  `Deepwiki, Context7 3 times` form, and `wire_from_display` inverts the
  display name for the context replay. `capitalize_server`/
  `capitalize_display` upcase the server's first character (`deepwiki` →
  `Deepwiki`) for the **render seams only** — the cell header, the
  `Calling`/`Called` lines, the permission prompt's label and the `/mcp`
  detail headline: the recorded `ToolCall::name` keeps the configured
  spelling because `wire_from_display` preserves case, so a capitalized
  record would replay as `mcp__Deepwiki__…`, a tool the model was never
  offered (the `the_display_capitalization_never_reaches_the_wire` test is
  the guard). The rule keys (`permissions.json`) and the model-facing
  classifier prompt stay on the raw spelling for the same reason.
- `mcp::protocol` — JSON-RPC 2.0 framing (`request`/`notification` builders,
  `Response` parse with `result`/`error` split, `RpcError` keeping the
  error's `data` whole — `-32022` names the server's versions there), **both
  eras' vocabularies**: the modern (2026-07-28, `PROTOCOL_VERSION`) side —
  `request_meta`/`with_meta` (the `io.modelcontextprotocol/*` `_meta` block
  every modern request carries: version, `clientInfo`, and
  `client_capabilities`),
  `discover_params`/`parse_discover` (`server/discover`, whose `serverInfo`
  rides the result's `_meta`, never a top-level field), `is_modern_error`
  (the `-32020`/`-32021`/`-32022` allowlist era detection keys on),
  `unsupported_versions` + `choose_version` (the `-32022` negotiation) —
  and the legacy side:
  the `initialize` params (`initialize_params_for`, proposing
  `LEGACY_PROTOCOL_VERSION` `2025-11-25` by default) and result parse
  (`ServerIdentity`: the settled `protocol_version`, name, version,
  capabilities, instructions); plus the era-neutral `tools/list` page parse
  (`McpToolInfo { name, description, input_schema }`, cursor-chained). A page
  of any list is **read an entry at a time** (`page_entries`), never built
  whole, so one entry that can't be read costs only itself, and a tool's
  schema is kept as its text (`JsonText`), being kept for as long as the
  server is connected (`docs/performance/memory.md` *An MCP server's tools*).
  Then the **model's copy of a schema** — every request carries it as the
  function's `parameters`, so one a provider refuses fails every turn:
  `model_input_schema` always roots it at `{"type": "object", "properties":
  {…}}` (both API families insist on the pair), drops `$schema` and a
  `required` that isn't a list of names, and folds a root
  `oneOf`/`anyOf`/`allOf` (refused at the top by Anthropic) into the one
  object — every branch's properties, required where `allOf` requires or
  every alternative does, `FOLDED_SCHEMA_NOTE` at the front of the
  description for alternatives — while `input_schema_problem` names what
  no repair fixes (a root type other than `object`, a parameter name
  outside `^[a-zA-Z0-9_.-]{1,64}$`, a schema nested so deep that it couldn't
  be read again from the definition a request carries), and the connect sets
  such a tool aside as an `ExcludedTool` the `/mcp` server page lists under
  *Not offered to the model*, with a legacy server's tools that only run as
  the experimental tasks of 2025-11-25 (`task_only_tools`,
  `docs/extensions/mcp-tasks.md`); the
  `tools/call` params builder, and the result mapping: `CallToolResult` →
  the cell/model text — text items are their text, in order (a lone one
  verbatim), and binary content is **described, never dumped**: the first
  `image` item becomes a `data:` URL riding `ToolOutcome::image` (the
  `read` tool's channel, so a vision model *sees* an MCP image) under an
  `[image: …]` line, while a second image, `audio` and a blob `resource`
  each leave a one-line placeholder naming the type and size (base64 in the
  text spent the 64 KiB output cap on noise), a `resource_link` says what it
  links to, an embedded text resource is its text, and an unknown item is
  JSON with any long string cut to its length; `structuredContent` stands
  in when nothing else came, and `is_error` → the red cell.
  `parse_incoming` reads what real servers send rather than what JSON-RPC
  says: an id echoed as `"5"` or `5.0`, an `"error": null` beside a result,
  and an error with `id: null` (`Incoming::OrphanError` — taken for the
  answer to the request that waits, when only one does; dropped, it left that
  request waiting out its deadline), with a server's own request kept as
  `Incoming::Request` for the transport to answer. An answer's result is
  handed on **as the text it came as**: the thread that reads the server
  passes over it, and whoever asked reads it. One that can't be read (half a
  surrogate pair, a nesting past 127 levels) fails its request at once, where it was
  taken for noise and the request waited out its deadline. **2026-07-28's result
  rules**: a result says what it is in its `resultType`.
  `result_type_problem` passes an absent one (an earlier server) and
  `complete`, and calls anything unknown invalid. `input_required` reads the
  one that isn't an answer yet — questions for the user, or only a state to
  come back with — and `retry_params` is the same request again with the
  answers and the state (`docs/extensions/mcp-elicitation.md` *How it
  travels*); `mcp::created_task` reads the one that is a task's handle. A
  `-32021`'s `requiredCapabilities` ride the error text the model reads.
- `mcp::headers` — the streamable-HTTP request-metadata headers:
  `header_value` (the `Mcp-Name`/`Mcp-Param-{Name}` value encoding, the
  `=?base64?…?=` sentinel around a value that isn't plain printable ASCII,
  has whitespace at an end, matches that sentinel shape, or is empty — an
  intermediary may drop an empty header, every server decodes the
  sentinel) and **`x-mcp-header`** (2026-07-28, SEP-2243: a tool marking
  parameters whose values must also ride the request as headers, for a
  gateway that routes without reading bodies — a MUST for a client on
  streamable HTTP). `param_headers` reads a tool's declarations or refuses
  the tool, the reference TypeScript SDK's rules exactly: an RFC 9110
  token for a name, case-insensitively unique, on a property typed
  `string`, `integer` or `boolean` (no `number`, no type union) that a
  chain of `properties` keys reaches — an annotation under `items`, a
  combinator, a conditional or `$defs` makes the tool invalid.
  `param_header_values` reads each value at its exact path (absent or
  `null` → no header; a non-primitive or an integer past 2^53 − 1 → none
  rather than a malformed one), and `strip_header_annotations` takes them
  out of the model's copy of the schema, schema-aware (a *property named*
  `x-mcp-header` stays).
- `mcp::prompts` — what a server offers as prompts, the command each becomes
  and the text one loads (`docs/extensions/mcp-prompts.md`).
- `mcp::resources` — what it has to read: the list, the templates, one's text
  and the kinds that are described instead
  (`docs/extensions/mcp-resources.md`).
- `mcp::skills` and `mcp::yaml` — its skills: an entry and the rules it
  keeps, the check of each file, and the strict reader of a `SKILL.md`'s
  frontmatter (`docs/extensions/mcp-skills.md`).
- `mcp::elicitation` — a question to the user: the fields a form may have,
  what each takes, and the answer's shape
  (`docs/extensions/mcp-elicitation.md`).
- `mcp::tasks` — a call the server keeps as a task: its handle, and what is
  said of it each time it is asked after (`docs/extensions/mcp-tasks.md`).
- `mcp::sse` — the Server-Sent-Events frame parser (`data:`/`event:` lines,
  multi-line data, comment lines) shared by both HTTP transports; pure over
  `&str` pushes, tested without a socket. An event's data is bounded like a
  message (`EventTooLarge` past the transports' 16 MiB), so a server sending
  `data:` lines with no blank one to end them cannot grow the process
  without end.
- `mcp::status` — what the UI consumes: `McpServerSnapshot { name, scope,
  config_path, config, status, auth, identity, … }` with the tools, prompts,
  resources and skills it offers (shared with the manager, since one is taken
  at every event), each list's own error where one couldn't be read, and
  `McpServerStatus` (`Connected`/`Pending`/`NeedsAuth`/`Failed(reason)`/
  `Disabled`/`AwaitingReview`/`Off`), the status glyph/label mapping — `glyph()` and `label()` kept
  **separate** on both `McpServerStatus` and `McpAuthState` so a renderer can
  colour the glyph by state without splitting a string it didn't build, with
  `status_line()` composing the list row's `✔ connected · 3 tools` (the tool
  count is the *list's*: the detail page counts everything the server has in
  its `Capabilities:` row and must not say it twice) — the **`auth_state`
  rule** (below), and the parameter listing a tool detail page renders from an
  `input_schema`.

### The `Auth:` row — five truths, not two

Two states made "no stored token" cover both *the server never asked* and
*the login is gone*, so DeepWiki — which has no authentication at all —
reported `✘ not authenticated` beside `✔ connected`. `mcp::auth_state`
derives five, in this order:

| State | Row | When |
|---|---|---|
| `Header` | `✔ authenticated (config header)` | the config carries its own `Authorization` header |
| `Expired` | `✘ expired` | tokens stored **and** the server refusing them |
| `Authenticated` | `✔ authenticated` | tokens stored |
| `NotRequired` | `✔ authenticated` | connected while presenting nothing |
| `NotAuthenticated` | `✘ not authenticated` | remote, no tokens, not serving |

A configured header outranks a stored grant because **the transport does
the same** — it sends the header and never the bearer — so reporting the
grant would offer to re-run and clear a login the server never sees. Only
a stdio server gets no row: there is no remote server to authenticate
*to*. A public server's row is **shown, not hidden**: whether a login is
wanted here is the question the row exists to answer, and silence just
leaves the user wondering. Red is reserved for the two states the user can
act on.

**Why `NotRequired` reports the settled row rather than its own wording.**
It said `◯ not needed` for a while, which is the *precise* truth and the
wrong emphasis: it reads as a caveat hung off `✔ connected`, and the
question the user is actually asking — "am I cleared to use this server?"
— has the same answer here as for a stored grant. So the row says so, and
the **state stays distinct** where distinctness earns its keep: it is what
withholds `Re-authenticate` and `Clear authentication`, because there is
no grant to re-run or delete. Display collapses two states; behaviour does
not.

The actions follow the same derivation: a stored grant (live or expired)
affords `Re-authenticate` + `Clear authentication` — so a dead grant is
removable from the very page that reports it, where it used to be
editable only by hand — a `NotAuthenticated` server affords `Authenticate`
(reachable now from the connected and failed pages too, not only from
needs-auth), and a header or a public server affords neither.

### Servers that list their tools to anyone (Google's)

Google's MCP servers (`drivemcp.googleapis.com`, `calendarmcp.googleapis.com`,
`gmailmcp.googleapis.com`, …) answer the connect and list their tools without
a token, then refuse every call with a 401. Connected that way, one read
`✔ connected` and `✔ authenticated` (`NotRequired`), and the model was
offered tools that could only fail. Their sign-in provider,
`accounts.google.com`, registers no apps by itself — no dynamic
registration, no client metadata documents — so this app can't sign in to
them without an OAuth client the user creates in Google Cloud
(*Pre-registered clients*, below).

**A server of this kind waits for a sign-in.** An anonymous connect to one
(remote, no stored grant, no `Authorization` header) is **held**: it reads
`△ needs authentication` and `Auth: ✘ not authenticated`, the connection is
dropped, and none of its tools are offered to the model, the main session's
or a subagent's, so neither are its instructions. The connect worker holds
it when:

- the user has an OAuth client of their own for it — the entry names one
  (`oauth.clientId`), or one was entered on the auth page and is kept with
  the tokens (`ServerState::kept_client`) — a login the user asked for,
  whatever the server lets through; or
- `oauth::protected_without_registration` says so: the server publishes
  protected-resource metadata (RFC 9728, a document whose `resource` is its
  own) naming an authorization server whose metadata offers no
  `registration_endpoint`.

The second check runs on its own thread **beside** the handshake, so a
server that publishes no metadata — DeepWiki, Cloudflare's docs — connects
no slower; each document gets five seconds (`PROBE_TIMEOUT`), and a
document that can't be read never holds a server that connected: only
positive evidence does.

**Why not "publishes OAuth metadata" alone.** That was the first idea, and
it is wrong: Hugging Face (`huggingface.co/mcp`), Context7
(`mcp.context7.com/mcp`) and Exa (`mcp.exa.ai/mcp`) publish the same
metadata and serve calls without a token — sign-in is optional there — so
that rule would cut off three servers that work. Their providers register
apps; Google's doesn't. The registration check is a heuristic, not a
guarantee: a server with optional sign-in through a provider that registers
no apps would be held too. `live_google_servers_wait_for_sign_in_while_open_ones_connect`
(`tests/live_mcp.rs`, ignored by default) checks both sides against the real
servers.

Pressing **Authenticate** on a held server with no client of the user's
turns the auth page into the **client form** (*The client form*, below): the
provider registers no clients itself, so the page asks for the one the user
created with it — where it used to end on a toast telling them to edit a
file. Signing in to Google's servers this way is still **experimental** — it
follows Google's published metadata (the trailing-slash issuer, the 401
whose metadata URL names the tool rather than the server, the parameters
that get a refresh token) but has not been tried end to end against Google.
What stays future work: Client ID Metadata Documents for the providers that
offer them (Devin's), and a verified Google sign-in.

`src/llm/mcp/` (boundary, verified hermetically against in-process fixtures —
a scripted `sh` stdio server, `std::net::TcpListener` HTTP servers):

- `transport` — the three transports behind one `request`/`notify` surface:
  - **stdio**: the configured command launched **detached from the TUI's
    terminal**. On Unix this is `exec {command line}`, each word quoted
    for `sh`, through `subprocess`'s tier walk (`docs/tools/tty-detach.md`).
    The server has no controlling terminal: a program prompting on
    `/dev/tty` cannot read the keystrokes meant for the TUI. On Windows the
    server is a native executable with separate arguments, no console and a
    Job Object (`docs/architecture/windows.md`). A missing command is
    refused by name. Env merged
    over the session's, minus the herdr pane id — a server can be an agent
    whose herdr hook would take the TUI's pane over (`docs/cli/herdr.md`).
    Writes go through a **writer thread** — a server that stops reading
    its stdin (busy in a synchronous tool) costs a call its deadline, where
    a request bigger than the pipe used to block the turn's thread in
    `write_all` for good — and a reader thread turns stdout lines into
    messages, decoded lossily (one line in Latin-1 used to end the
    session) and bounded at 16 MiB. stderr is drained in chunks, never
    lines — a progress bar redrawn with `\r` never ends one, and a reader
    that stopped would leave the server to die of `EPIPE` — into a 4 KiB
    tail that a failed connect folds into its message, read *after* the
    failure (it was read at spawn, and always empty). Requests are
    newline-delimited JSON, answers matched by id; a late answer to a
    request already given up on is dropped, as the spec says, instead of
    kept for good. A request given up on — Esc, its deadline — is
    **cancelled on the server** with `notifications/cancelled` naming it
    (a MUST on stdio, where there is no stream to close; never for
    `initialize`). One that still waits behind what a server that stopped
    reading hasn't taken is never written, nor is word of it: read later, a
    call nobody waits for would be run all the same (`stdio::Departure`).
    A turn already cancelled sends nothing at all. A
    legacy server's own request is answered on stdin, as over HTTP; a modern
    client MUST NOT write responses, and doesn't. Stopping a server follows
    the spec: close stdin and allow time to exit on its own. Unix then
    signals the process group with `SIGTERM`, waits again, and uses `SIGKILL`
    if needed; Windows terminates the Job. Descendants are stopped even if
    the original process has already exited. A transport dropped mid-session
    (a reconnect, a disable) is stopped off the dropping thread with 2 s per
    step; a quit stops every server at once, 300 ms per step
    and one bound for all (`McpManager::shutdown`), so a quit waits for a
    well-behaved server's exit and never for a stuck one.
  - **streamable HTTP**: POST per message (`Accept: application/json,
    text/event-stream`), the response either a JSON body or an SSE stream
    drained until the request's id answers. **Legacy mode** captures the
    `Mcp-Session-Id` response header at initialize and echoes it
    thereafter, with the `MCP-Protocol-Version` header once settled;
    **modern mode** is stateless — the `_meta` block in every request, the
    version header from the first probe (it MUST match the `_meta`), plus
    `Mcp-Method` on every request, `Mcp-Name` on one that is about a named
    thing — a tool, a prompt, a resource's URI, a task's id (the
    `header_value` sentinel encoding for non-header-safe names) — and the
    tool's `Mcp-Param-{Name}` mirrors, and no sessions. The connect's
    tools listing (`client::list_tools`, shared by both eras) refuses a tool
    whose `x-mcp-header` annotations break the rules — an `ExcludedTool`
    like any other, so it costs only itself — and arms the transport with
    the rest's declarations; a call the server still refuses `400
    HeaderMismatch` (`-32020`) lists the tools again, records the fresh
    listing, and is retried once, the spec's SHOULD (a changed schema is
    the usual cause). A 4xx whose body parses as a JSON-RPC error — its
    id or `id: null`, the SDKs' transport-level shape — surfaces as that
    error (a modern server answers version/header problems as `400` + a
    modern error body); **only 400, 404 and 405** without one are the
    refusal the SSE fallback keys on (`TransportError::HttpRefused` — the
    spec's three), while a 403, a 429 or a redirect not followed is the
    server's answer, reported as such, and a **403 whose challenge says
    `insufficient_scope`** is an authentication state like a 401
    (`NeedsAuth`, the challenge kept for the step-up). A notification's 2xx
    is its acceptance whatever the body, which is never read — a server
    holding it open must not hold up the handshake.

    Every POST is a task on the **one network thread** the remote servers
    share (`transport/net.rs`, *Requests beside each other* below), bounded by
    **its own request's budget** and nothing else. The pooled client's 60 s
    stall guard used to be the effective limit, so a tool taking 61–120 s
    failed on HTTP while the same tool worked on stdio, and raising
    `ALTER_ZERO_MCP_TOOL_TIMEOUT_MS` did nothing. A request given up on (Esc,
    the deadline) ends its task, which closes its response stream there and
    then — closing it *is* streamable HTTP's cancellation. Each message is
    bounded at 16 MiB (`MAX_MESSAGE_BYTES`, Claude Code's bound) and read with
    lossy UTF-8.
    The client follows a **redirect only within the request's origin**
    (`llm::mcp_http_client`, ten hops): every MCP request carries the
    config's headers, which reqwest — stripping only `Authorization` and
    cookies across hosts — would otherwise hand to wherever a server
    bounced it.

    On a response stream, a **legacy** server may send its own request and
    wait for the answer before its result. `elicitation/create` goes to the
    user (`docs/extensions/mcp-elicitation.md`); the rest is answered at once,
    `ping` with `{}` and anything else `-32601` (`mcp::server_request_answer`).
    Either way by a POST of its own, session id and all, sixteen at a time;
    unanswered, the call sat out its whole deadline. A modern stream
    that **ends before its answer** loses the request — 2026-07-28 removed
    resumption and says the client MUST re-issue it under a new id — so it
    is re-issued once.

    A **legacy** server may do that on purpose, so that a long call holds no
    connection, and give the answer later. The rest is asked for with a GET that
    names the last event that had an id (`Last-Event-ID`), after the wait the
    stream's `retry:` named (never under 100 ms, whatever it says) or a growing
    one, and again each time that stream ends too, for as long as the call has
    time (`Wire::read_answer`). The answer is lost when no event had an id, when
    the last id was empty (how a server takes the place back,
    `SseParser::last_id`), when the server gives no such stream, or after five
    tries in a row that came to nothing. The call itself is **never made again**:
    it may have done its work.
    A 401 or an expired session met while asking counts as lost for the same
    reason, since either would have the manager send the call once more.

    A session id is captured only in legacy mode: a
    modern answer naming one anyway is never echoed back. A **404 to a request that
    carried a session id** means that session is gone (a restart, an idle
    timeout): the spec's answer is a fresh `initialize` at the settled
    revision, a repeated `notifications/initialized`, and a replay of the
    request — so a server recycling its sessions costs a round trip instead
    of the whole connection. The re-handshake's own failure is returned
    intact, because masking it would hide a 401 underneath, which is the
    very signal the token refresh acts on. Gated on having *sent* a session
    id, since a sessionless modern server answers an unknown **method**
    with 404.
  - **legacy HTTP+SSE**: GET opens the event stream, the
    first `endpoint` event names the POST target (resolved against the
    base URL — and **refused when it names another origin**, host, port or
    scheme: every POST carries the bearer and the configured headers, so a
    stream pointing elsewhere, or downgrading `https` to `http`, would hand
    them over; the reference SDK refuses the same), requests POST there under
    the same deadline and cancel as every other wait (it used to block the
    turn's thread), and answers arrive on the stream. What the server asks on
    the stream is answered with a POST. A 401 or step-up 403 keeps its
    `WWW-Authenticate` challenge, which the POST side used to drop. The
    stream is closed as the transport is dropped, where it used to hold the
    connection, and a thread, for good. A byte-order mark opening the stream
    is stripped (the SSE spec's rule; kept, it made the `endpoint` event never
    arrive).

  **Every request to a remote server names this client**: `User-Agent:
  alter-zero/{version}` (`mcp::user_agent` — the `clientInfo` name and
  version as HTTP's `name/version` product), on both remote transports and
  everything they send: each POST, the change stream, a legacy stream and
  its POSTs, the answer to a server's own request. It is set on the HTTP
  client they share (`llm::mcp_http_client`) rather than on each request, so
  no request can be written without it, and an entry whose `headers` name a
  `User-Agent` of their own sends that one instead. The HTTP library sends
  none by itself, and a request naming no client is what a gateway's stock
  rules turn away — a firewall's managed rule set, a CDN's browser check —
  with a `403` web page of the gateway's, the server never asked. That is
  how a server that was up and answering read `✘ failed` here:
  `spark.platform.askable.com/mcp/participant` showed `HTTP 403` over
  nginx's page, where the server's own answer, once a request reaches it,
  is the `401` that starts its sign-in.

  **A refusal is reported in the server's words, and markup isn't words.**
  A refused request's body rides the message on one bounded line
  (`mcp::body_line`) — except a **web page**, which is what a gateway, a
  firewall or a website's own error handler answers with: that is described
  by its title, `HTTP 403: a web page titled "403 Forbidden"`, where the
  page printed whole put its tags on the `/mcp` page as the server's reason.
  The sign-in's refusals read the same way (a registration, an exchange, a
  renewal). And **a request that got no answer says why**: the HTTP
  library's own words name only the URL (`error sending request for url
  (…)`), so the message carries every cause under them — the connection
  refused, no such host, a certificate nobody trusts, a proxy's tunnel that
  failed.

  **A connect rides out a server's bad moment.** The steps of a connect
  that are safe to send twice — `initialize`, its
  `notifications/initialized`, every page of `tools/list` — go again over
  streamable HTTP when they got no answer (the connection refused or
  dropped, a proxy's tunnel that failed) or an answer that says try again
  (`408`, `429`, `500`, `502`, `503`, `504`): after 250 ms, then after a
  second, three tries in all and every one inside the connect's own
  deadline (`Transport::request_retrying`/`notify_retrying`). A gateway
  answers `502` or `503` for a server that is still starting — a
  serverless one's cold start, a deploy — and one such answer used to
  leave the server `✘ failed`, its tools gone from the session, until
  someone pressed Reconnect. Two requests are never sent twice: the **era
  probe**, which is one question whatever it meets — the handshake comes
  next either way, and a server that answers an unknown method with a
  `500` must not cost every connect the pauses — and a **tool call**,
  which may have run before its answer was lost.

  All three give up when the turn's `CancelToken` is tripped (the
  hooks-runner contract — a hung server must not eat Esc) and enforce the
  configured deadlines; a notification takes the caller's deadline and cancel
  too, where it used to wait up to 60 s on a token nothing could cancel.
- `waiting` — what each of those waits on.

### Requests beside each other

A connection carries several requests at once: a tool call, a subagent's call to
the same server, a list read again, the questions a task is asked after with.
There used to be one at a time, behind the connection's lock, and a call that
took two minutes held the next one up for as long. A server with a question for
the user would have held up everything.

So a request is written under the lock, and waited for outside it
(`src/llm/mcp/waiting.rs`):

- **Each waits for its own answer** (`Answers`, by the request's id) and no
  longer than its own budget. An answer that arrives before its request waits is
  kept, up to eight of them. An error with no id is taken for the answer of the
  only request waiting, and for nobody's when there are two.
- **The clock stands still while the user is asked something**
  (`docs/extensions/mcp-elicitation.md`). A legacy server asks over the
  connection without saying for which request, so the connection's `Clock` is
  what is held, and no request on it runs out meanwhile.
- **A wait sleeps.** It is woken by its answer, by the turn being cancelled or by
  the clock, and looks at nothing in between. It used to look every 20 ms, which
  is fifty wakes a second for a question that stays on the screen over lunch
  (`docs/performance/idle-cpu.md`).
- **The remote servers share one thread** (`mcp-network`, `transport/net.rs`),
  started by the first that needs it. Each request, and each stream a server
  talks on, is a task there. A thread for each was the old way, and a stream held
  one for good.

A stdio server keeps its three threads (its input, its output, its errors), since a
pipe can't be waited on any other way without a second event loop.

`src/llm/mcp/`, continued:

- `client` — the per-server connect sequence, under **one deadline for
  the whole sequence** (the probe, the handshake, every page of the
  listing and an SSE fallback all draw on it — each request used to restart
  its own clock, so a slow, many-paged server took page count × budget),
  **era detection first** (the
  2026-07-28 spec's own recipe): one `server/discover` probe under the
  modern version (a bounded slice of the connect budget — a server that
  answers *nothing* still leaves room for the handshake). A discover result
  = a modern server: its identity parsed, no initialize, no initialized
  notification, straight to `tools/list`. One **without `supportedVersions`**
  is no such answer, since some older servers meet every method they don't know
  with an empty result: `initialize` is asked for first, and only a server that
  refuses it is taken at its word. A **modern error** (`-32020`/
  `-32021`/`-32022` — an allowlist, never one specific code: legacy servers
  answer unknown pre-initialize requests with implementation-defined errors,
  commonly `-32601`) is a modern server that can't do our revision — a
  `-32022` naming a legacy revision we speak falls back to `initialize`
  proposing exactly that; nothing shared fails with both lists in the
  message. **Anything else** — a legacy error code, an HTTP refusal, a dead
  probe — is a legacy server: `set_legacy()` → `initialize` (proposing
  `2025-11-25`, the newest handshake revision) → `notifications/initialized`
  → `tools/list` (cursors drained — an empty-string cursor continues the
  listing, as 2026-07-28 requires, and the drain stops at **any** cursor
  it has already sent, not only an immediate repeat, or at one over
  64 KiB; a name repeated across pages is listed once; and no list is read
  past 100 pages, 2048 entries or 16 MiB, the most one message may hold,
  as all of it is kept while the server is connected), the settled
  revision echoed on later
  requests. **The settled revision is always the server's own answer**:
  `initialize`'s `protocolVersion` on the legacy side (our proposal only
  stands in when a pre-`protocolVersion` server names none), and on the
  modern side the newest revision the discover result's `supportedVersions`
  and ours share — a list that names no revision we can speak modern hands
  off to the handshake at the one it *did* name, which is what asking is
  for. Nothing about the previous connect is consulted. A bare-`url`
  config whose `initialize` is refused (`Handshake::Refused`) tries the
  legacy transport, and when that fails too the message keeps **both**
  answers, the streamable one first — it is usually the one that explains.
  A 401 anywhere
  (or the http→sse fallback both failing with one) resolves as
  **NeedsAuth**, carrying the `WWW-Authenticate` detail for the OAuth
  discovery — auth outranks era, and detection re-runs on the authenticated
  reconnect.

  **The verdict is never remembered.** The spec allows persisting it
  (`SHOULD` cache for the server process's or origin's lifetime, `MAY`
  persist across restarts) and a `{config_home}/mcp-era.json` used to,
  keyed by the server's `target()`. It was wrong, and the way it was wrong
  is the whole reason this paragraph is here: **a dual-era server answers
  the legacy handshake happily.** So a remembered `legacy` verdict never
  failed, never re-probed, and never corrected itself — the server the user
  connected to spoke `2026-07-28`, and the `Protocol:` row read
  `2025-11-25` for good. (The cache's own escape hatch — "a server that
  changed era simply fails once and re-probes" — only fires against a
  modern-**only** server; the servers that actually gain modern support
  keep their handshake, which is exactly what makes them upgradable.)

  And the wrong verdict did not even need a wrong *server*: the fallback
  arm is "anything that is not a modern error", so a probe that timed out,
  met a proxy blip, or reached a server still finishing its boot wrote
  `legacy` just as confidently as one that got `-32601` — permanently,
  from a single unlucky first contact. A cache whose only correction
  mechanism is a failure it has just made impossible is not a cache. The
  era is a fact about the server *now*, so it is re-derived at every
  connect, and the file is swept away at startup
  (`config::remove_retired_mcp_era_cache`) rather than left holding a stale
  revision beside a feature that no longer exists.

  When a revision on the `/mcp` page still looks wrong, the answer is one
  command away and involves no TUI at all: `cargo run --example mcp_probe --
  {url|command}` runs this very connect sequence and prints what the server
  replied — identity, revision, capabilities, tools. Against a server that
  wants a sign-in it runs the sign-in's discovery too — the metadata
  documents only: nothing is registered and no browser opens — and prints
  the authorization server it found, where it signs in and trades the code,
  whether it registers clients itself, and the scopes that would be asked
  for, so "why can't I authenticate?" has the same one-command answer.

  What that costs is one round trip per connect — sub-millisecond on stdio,
  one RTT on HTTP (measured against three live servers: 0.43 s, 0.69 s,
  0.93 s for the *whole* connect, probe included) — and, against a server
  that **ignores** unknown methods instead of erroring them (which JSON-RPC
  forbids), the `MODERN_PROBE_TIMEOUT` slice before the handshake. That is
  paid on a background worker while the TUI runs, and it buys a revision
  that is true every time it is shown.
- `oauth` — the RFC-shaped authorization-code + PKCE flow: protected-resource
  metadata (RFC 9728) → authorization-server metadata (RFC 8414, with the
  OIDC fallback path) → dynamic client registration (RFC 7591) when offered
  (`application_type: "native"` — the 2026-07-28 requirement whose OIDC
  default of `web` rejects a CLI's loopback redirect) → the authorize URL
  (S256 challenge, `state`, RFC 8707 `resource`, and `offline_access`
  folded into the scopes **only when the AS metadata offers it** —
  SEP-2207's refresh-capable grant, never added blind) → a loopback
  callback server *and* the paste-the-redirect-URL fallback — both
  accepted, whichever lands first → the token exchange.

  **The response is checked before anything is redeemed**
  (`loopback::check_auth_response`, the same rules for the callback and a
  paste):
  the `state` is **required** and must be this flow's — a response without
  one can't be told from a forged one (RFC 6749 §10.12), where it used to
  be accepted — then the RFC 9207 `iss` must name the discovered issuer
  (byte-for-byte, absence rejected when the metadata advertised the
  parameter), and only then does the content count. A response that fails
  either check is **turned away and the wait goes on**: a stray request, a
  previous attempt's redirect or a forged one can't end the sign-in (the
  browser gets a 400 page saying so; a paste gets a reason on the auth page
  through `AuthProgress::on_paste_rejected`). One that passes and carries
  `error=` — the user declining on the consent screen — **ends the
  sign-in with the authorization server's own reason**, where it used to
  leave the flow waiting five minutes for a code that would never come.

  **The callback server** is `llm::loopback`, the one every browser
  sign-in shares — this flow, ChatGPT's and the Anthropic Console's, which
  carried the same hand-rolled loop and the same weaknesses
  (`CallbackServer::bind` over a list of ports, `0` for an ephemeral one,
  and a path, `wait_for_code` over the flow's `Expected` state and issuer,
  its `Pages` wording and an optional paste channel). It listens on
  `127.0.0.1` **and** `[::1]` on the same port, since the redirect names
  `localhost` and a browser may resolve it to either (IPv4 alone where the
  machine has no IPv6 loopback). Each connection is served on a thread of
  its own (`serve_connection`, at most `MAX_CONNECTIONS` at once) with a
  read timeout, reading the
  whole request head before it answers: the old loop read each connection
  inline with no timeout, so a browser **preconnect** — a socket opened and
  never written — blocked the wait, Esc and the paste field with it, until
  the browser gave up on the socket; and on macOS an accepted socket
  inherits the listener's non-blocking mode, so a request still on its way
  read as empty and its code was lost. Anything but `GET /callback` is a
  404, and the page the browser lands on says what actually happened —
  received, refused (the authorization server's own words set apart), or
  not this sign-in's — in the project's own dress: the mascot in pixels
  over a serif headline, its colours and motion saying how it went, every
  word from outside escaped and nothing fetched (`docs/providers/callback-page.md`).
  The page carries its own icon, so the browser no longer asks the callback
  for `/favicon.ico`.

  **The client** follows SEP-2352: client credentials are kept with the
  issuer that registered them (`StoredTokens::issuer`; a grant stored before
  that is matched by its token endpoint) and are **never presented to
  another authorization server** — a server whose metadata now names a new
  one registers afresh (`reusable_client`). A reused client signs in on the
  port it registered (`StoredTokens::redirect_uri`) when that port is free,
  since an authorization server may match the registered redirect exactly —
  RFC 8252's loopback port leniency is a SHOULD — and **registers again**
  when it isn't, where the old flow sent a redirect the server had never
  seen and left the user on the server's error page. Registration asks for
  `token_endpoint_auth_method: "none"` unless the metadata lists methods
  without it, then for the secret method it offers (`client_secret_basic`
  first, RFC 6749's default); a client registered with
  `client_secret_basic` authenticates with HTTP Basic, neither half in the
  body (`client_authentication`, the exchange and every refresh alike).
  It also **names the scopes the sign-in is about to ask for** (RFC 7591's
  `scope`, left out when it asks for none — the scopes are settled before
  the registration for that reason): an authorization server may keep a
  client to the scopes it registered with, and one that does turns the
  authorize request away — `invalid_scope`, after the browser has opened —
  from a client that registered none.
  A refused registration or exchange carries the server's own `error` and
  `error_description` (`oauth_error_detail`) rather than a bare status, and
  a server offering no registration says how to add a pre-registered
  client (below).

  **Pre-registered clients.** Some authorization servers register no
  clients at all — Google's, for its MCP servers (`calendarmcp.googleapis.com`
  and friends): the user creates an OAuth client in the provider's console
  and the MCP client signs in as it. A remote entry names it in the `oauth`
  object other MCP clients write (`mcp::OAuthClientConfig`):

  ```json
  "calendar": {
    "type": "http",
    "url": "https://calendarmcp.googleapis.com/mcp/v1",
    "oauth": { "clientId": "123.apps.googleusercontent.com",
               "callbackPort": 8976,
               "scopes": ["https://www.googleapis.com/auth/calendar"] }
  }
  ```

  `clientId` is the client; `callbackPort` the port its registered redirect
  URI names (`http://localhost:{port}/callback`) — bound **exactly**, the
  sign-in failing with the port named when it is taken, since the provider
  was told that one (a native/desktop client, which takes any loopback port
  per RFC 8252, can leave it out); `scopes`, a string or a list, is asked
  for as written in place of what discovery suggests. The secret is best
  kept out of the file: `alter-zero mcp add … --client-id … --client-secret`
  keeps it in the token store's `clients` section (`save_client_secret` —
  owner-only, apart from the login so "Clear authentication" leaves it), and
  a `clientSecret` in the entry, `${VAR}`-expanded like the rest of it, is
  read too — under the same provider-key guard, which covers the `oauth`
  values of a project's remote server. A secret kept in the store, by that
  command or typed in `/mcp`, outranks the file's. `run_auth_flow` (over a
  `SignIn`: the server, its challenge, the store, this client) uses the
  entry's client ahead of any reused or registered one and never registers
  — a client entered in `/mcp` outranks it (*The client form*, below);
  authenticates it as a public client without a secret, or with one in the
  form body unless the server takes only HTTP Basic
  (`configured_auth_method`); and stores the id and secret with the grant,
  so a refresh presents them too. An authorization server with needs of its
  own gets them on the authorize URL (`provider_authorize_params`): Google
  issues a refresh token only for `access_type=offline` and re-issues one
  only with `prompt=consent`, or the login lapses within the hour. A
  server whose entry names a client waits for that login even when it let
  an anonymous connect through (*Servers that list their tools to anyone*,
  above), and signing in to Google's this way is **experimental**: it
  follows Google's published metadata, but has not been tried end to end.
  The review's `ServerParts` names an `oauth` change (`the OAuth client`).

  **Other clients' spellings.** One parser reads every file — the user's
  own `mcp.json`, a project's, a plugin's — so each spelling below works
  in all of them:

  - Each `oauth` field is read under its camelCase name or codex's
    snake_case one: `clientId`/`client_id`, `clientSecret`/`client_secret`,
    `callbackPort`/`callback_port`, `callbackUrl`/`callback_url`. Where an
    entry has both spellings of one field, the camelCase one is read, and
    an error names the key as it was written. Rendered back, an entry uses
    camelCase.
  - `scopes` may sit at the entry's top level, where codex puts it. It is
    read when the `oauth` block names none, and an entry with top-level
    `scopes` and no `oauth` block gets one holding just them.
  - A `clientId` or `clientSecret` whose whole value is wrapped in `<` …
    `>` (`<GMAIL_PUBLIC_CLIENT_ID>`, `<your-client-id>`) is a template's
    unfilled slot and is read as not given (`is_placeholder`). Such an
    entry names no client: the sign-in registers one where it can and asks
    for one on the `/mcp` page where it can't, on the entry's
    `callbackPort` and asking for its scopes, whichever client signs in.
  - `callbackUrl` is the whole redirect URI the entry's client registered
    — `http://` on `localhost`, `127.0.0.1` or `[::1]`, on any path (the
    root `/` included, and no path at all is `/`), and no query, fragment
    or user info; anything else is an entry error, and so is a port in it that `callbackPort` contradicts. It applies only
    when the entry's own client signs in: the redirect URI sent on the
    authorize URL and at the token exchange is that URL as written (the
    bound port added when it names none), the listener binds
    `callbackPort`, else the URL's port, else any free one, and the
    callback is answered on the URL's path
    (`OAuthClientConfig::redirect_uri_on`, `callback_path`). The grant
    keeps it as its `redirect_uri`, the client form shows it while its
    fields describe the entry's own client, and `mcp get` prints it. A
    client entered in `/mcp` or registered by this app keeps
    `http://localhost:{port}/callback`.
  - `"type": "streamable_http"` is `http`.

  An entry's top-level `oauth_resource` is ignored on purpose: the spec
  binds the RFC 8707 `resource` to the MCP server's own URL, and the sign-in
  already derives it from discovery and checks it there (`discover`).
  `smoke.sh` Phase 164 drives both codex shapes on the real binary, each a
  plugin's server: a client left as a template slot is asked for on the
  entry's port and signs in with the entry's scopes, and an entry's own
  client signs in on its `callback_url` — again after Change OAuth client
  is entered through unedited, which keeps nothing.

  **The client form — a client entered in `/mcp`.** The spec's registration
  order ends on *"prompt the user to enter the client information if no
  other option is available"*, and the file and the command line were the
  only places to put one — a sign-in that needed a client ended on a toast
  quoting config keys. The flow now ends **asking**:
  `run_auth_flow` returns `Result<(), AuthError>`, and
  `AuthError::NeedsClient(ClientRequest)` is the request — who issues the
  client (`issuer`: the authorization server's own identifier, else its
  token endpoint's origin, `AuthServerMeta::authority`), the client id
  already on hand, whether a secret is kept for it, the port the next
  attempt listens on, and why the client on hand was not enough. The manager
  forwards it as `McpEvent::AuthNeedsClient` — never an `AuthDone` — and the
  auth page becomes the form over it (*The `/mcp` manager*, below). The flow
  asks when:

  - there is no client anywhere and **no `registration_endpoint`** — the
    case the form exists for;
  - a registration is **refused** (`try_register`'s `Refused`: a 4xx that is
    the server's decision — closed registration, an initial access token it
    wants, a redirect it won't take — never a 408, a 429, a 5xx or a dropped
    connection, which stay errors): registration is no way in there, which
    leaves a client of the user's own;
  - the token endpoint **turns the user's client away** after the browser
    round (`client_refused`: RFC 6749's `invalid_client` and
    `unauthorized_client`, and any refusal whose description names the
    client secret — Google answers a missing one with `invalid_request`:
    *"client_secret is missing."*). An entered client reopens the form with
    its id and port kept and the server's own words; the entry's own client
    is asked for its secret alone (`fixed_id`), whichever secret it sent —
    one kept for it, or the file's, which a secret typed now outranks.
    Neither form offers the secret just refused as kept: the field reads as
    optional on the whole form, where leaving it empty saves a public
    client, and as required on the secret-only one. A refused
    **registered** client is this app's problem and stays an error, as does
    a refused code or grant — a verdict on the login, not on the client;
  - an entered client's **port is taken**: the form's own field is where it
    changes.

  What the user enters is kept in the token store's `clients` section
  (`StoredClient` — `save_client`/`load_client`, the store's own locked
  read-modify-write) and **never in a config file**: a project's
  `.mcp.json` is shared and reviewed, a plugin's is an install, and writing
  a client into the user's own would rewrite a file they sync, so one place
  serves every scope:

  ```json
  "clients": {
    "https://calendarmcp.googleapis.com/mcp/v1": {
      "client_id": "123.apps.googleusercontent.com",
      "client_secret": "…",
      "callback_port": 8976,
      "issuer": "https://accounts.google.com"
    }
  }
  ```

  It is the section `mcp add --client-secret` already wrote, and its
  secret-only entry still reads: a record with no `client_id` is the secret
  of the client the server's **entry** names, and outranks the secret the
  entry's file spells. An entered client that signs in with that file's
  secret — the entry's own id entered on another port, its secret left as
  it was — says so instead of holding a copy (`"secret_from_entry": true`):
  the secret is read from the entry at each sign-in, and only while the
  entry still names that id. `issuer` is the binding the 2026-07-28 spec
  requires of static credentials (SEP-2352: *"MUST associate those
  credentials with the specific authorization server that issued them"*):
  `StoredClient::belongs_to` compares it with the discovered authority as
  written, and a client kept for another authorization server is **never
  presented** — the flow goes on to a registration where the new one offers
  it, and otherwise asks again, saying which server the kept client was
  created with (`moved_reason`). An entered client bound to no
  authorization server is presented to none, so the store reads it as
  nothing. A secret the command line kept has no issuer — no sign-in had
  seen the server — and binds to none.

  The order a sign-in picks its client in: one **entered here** for this
  authorization server first — it is what the user last said, and the one
  way to give a project's or a plugin's server another client without
  writing to a file that is not theirs — then the **entry's own**
  (`oauth.clientId`), with the secret kept for it ahead of the file's and
  its own port and `callbackUrl`, then a reused or new registration, then
  the request. An entered client signs in on **exactly its own port** —
  `callback_port`, else the entry's `callbackPort`, else
  `DEFAULT_CALLBACK_PORT` (8976) — and that default is fixed, never
  ephemeral, because the form shows the redirect URI *before* the user
  creates the client: a provider that matches redirect URIs exactly has to
  be told the very address the sign-in will send. One spelling serves both
  (`mcp::oauth_redirect_uri`), so the page cannot show an address the flow
  doesn't use. A port named exactly gets `PORT_HANDOFF_WAIT` (400 ms) to
  come free before it counts as taken (`bind_exactly`): a sign-in that
  supersedes another — the client just changed — wants the very port the old
  one holds until its next cancel poll.

  `McpManager::save_client` keeps what the form submits (`EnteredClient`)
  and starts the sign-in again; a client that can't be kept is reported as a
  failed sign-in rather than a flow that would only ask for it again. What
  is kept is `oauth::client_to_keep`'s to decide, from the form and what the
  store holds. The **entry's own client** — its id on the entry's exact
  port, both empty for one that takes any free port — keeps at most a
  secret: a typed one, as its secret-only record; with none typed nothing
  new is kept, a secret kept for it stays and an entered client in its place
  goes, so the entry's own client, its port and its `callbackUrl` are in
  effect again. **Any other client** is kept whole, bound to the issuer the
  form was opened under. With no secret typed it is a public client, unless
  the field was left on a secret the form called kept (`keep_secret`): then
  the secret in effect for that id stays — the same client's own, or, for
  the entry's id on another port, the one kept for the entry's client, else
  the file's (`secret_from_entry`). Never another id's secret, and never one
  kept for another authorization server.

  **A login goes with the client it was made as.** The grant keeps its own
  copy of the client's id and secret, so a login left behind by a change of
  client would go on presenting the old one at every refresh while `/mcp`
  named the new one. Saving a client whose id differs from the one the
  stored login was made as (`StoredTokens::client_id`) removes that login in
  the **same** locked read-modify-write as the client
  (`oauth::keep_entered_client` over the pure `record_entered_client`), and
  the manager drops the live connection, which still carries that login's
  bearer, so the page reads needs authentication until the sign-in that
  follows lands. The same id — a new secret, a new port — keeps the login.
  `forget_client` is one such write too (`forget_entered_client` over
  `forget_entered_record`): the entered client goes, and the login only
  when it was made as that client; then the server reconnects. "Clear
  authentication" still leaves the client, as it does a secret the command
  line kept. Nothing typed is ever logged: the form holds the secret as a
  `SecretValue`, and `StoredClient` and `EnteredClient` print `<redacted>`
  for it.

  **The sign-in's requests name this client too.** The metadata documents,
  the registration, the exchange and every renewal go out on
  `llm::mcp_auth_http_client`, which sends the `User-Agent` a server's own
  requests carry (above): an authorization server sits behind the same kind
  of gateway as its MCP server — usually the very same one — and a sign-in
  to a server behind one ended at discovery with the gateway's `403`.
  These requests follow any redirect, as a provider's do: they carry none
  of an entry's headers, and a metadata document may be served from
  elsewhere. Their answers are read up to 64 KiB (`AUTH_BODY_MAX_BYTES`, the
  cap the providers' token reads use): a success past it fails naming the
  cap, as an MCP message past its own does, and a refusal keeps its status.

  **The flow stops where it should.** The cancel token is checked between
  discovery, registration and the browser, so Esc during discovery never
  opens a browser afterwards; with no config home to keep the grant in, the
  flow says so before the browser opens; and the PKCE verifier and `state`
  come from the system's random source or the flow fails
  (`pkce_and_state`) — the old code fell back to zeroed bytes, a guessable
  state and a decorative PKCE. Tokens persist in `{config_home}/mcp-auth.json` keyed by
  server URL — the file created owner-only (0600) through a temp file of
  its own, never written first and narrowed after, in a 0700 directory
  when the save creates one — and ride every HTTP request as
  `Authorization: Bearer …`. A grant that can't be stored fails the
  sign-in instead of "succeeding" into nothing (no config home, a store
  that can't be written), and a store that exists but can't be read is an
  error, never "empty" — rewriting it would drop every other server's
  grant. "Clear authentication" deletes the entry, and says so only when
  the delete was written.

  **Every discovered document is checked before it is trusted** — the
  2026-07-28 authorization spec's MUSTs, and the reference TypeScript SDK's
  reading of them:
  - The **resource metadata** must be *this* server's (RFC 9728 §3.3,
    `resource_allowed`: same origin, the server's path under the
    document's `resource`); one for another resource is skipped, since it
    would point the flow at someone else's authorization server. Its
    `resource` is the RFC 8707 indicator the flow sends — authorize, token
    exchange **and** every refresh (kept on the grant as
    `StoredTokens::resource`, so a refreshed token's audience never drifts);
    without resource metadata, the canonical server URL (`canonical_resource`:
    lowercase scheme and host, no fragment, no lone `/`).
  - The **authorization-server metadata** is looked for where the spec
    says (`authorization_server_candidates`): for an issuer with a path,
    RFC 8414 path insertion, OIDC path insertion, then OIDC path
    **appending** — where Keycloak realms and Entra tenants publish, and
    which was never tried — and then, last, **the root document**: a server
    that mounts its metadata routes at the origin publishes there whatever
    path its issuer has, and a sign-in to one ended with nothing found.
    Wherever a document comes from, its `issuer` must be the issuer it was
    looked up for (RFC 8414 §3.3, `issuer_matches`, with the SDK's one
    trailing-slash tolerance) or it is skipped — which is what makes the
    root safe to read: for a path issuer it is usually some *other*
    issuer's document, and that one names itself. That validated issuer is
    the one RFC 9207's `iss` is then held to.
  - Its endpoints must be **HTTPS** (`endpoint_is_secure`; loopback exempt
    for a server under development), and it must support **PKCE with
    S256**: metadata listing `code_challenge_methods_supported` without it
    is refused, while metadata listing none is let through as the SDK does —
    the spec's "MUST refuse" would turn away servers that support PKCE and
    merely don't say so (`pkce_problem`).
  - A `WWW-Authenticate` challenge is parsed as RFC 9110 auth-params, the
    parameter matched **by name** (`challenge_param`): the old substring
    search found `scope` inside `insufficient_scope`, so the step-up
    challenge the spec itself shows carried no scope.
  - A re-authorization asks for the **union** of the scopes granted before
    and the ones the server now wants (`scope_union`, the step-up rule) —
    a `403 insufficient_scope` arrives as `NeedsAuth` with its challenge,
    and Authenticate on `/mcp` then asks for exactly that.

  Two things the flow must get right or the grant is born unrenewable:
  **`offline_access`** is what actually buys a refresh token, and SEP-2207
  deliberately keeps it out of the *protected resource's* metadata
  ("refresh tokens are not a resource requirement"), so it can only come
  from the authorization server's own catalogue — Vercel is exactly this
  shape (resource `openid`, AS `offline_access`), and without the union its
  grant has nothing to renew. And OIDC only *releases* that refresh token
  when consent is actually shown, so the authorize URL carries
  **`prompt=consent`** whenever the scope asks for it; a silent
  re-authorization returns an access token alone, the same dead end as
  never asking. The scope is the resource's (or, ahead of it, the **401
  challenge's own `scope`**, which the spec makes authoritative for the
  operation refused) plus `offline_access` when the AS advertises it —
  **never** the AS's whole catalogue, which strict providers answer with
  `invalid_scope`, and never `offline_access` alone, which is not a
  resource request.

  **Token refresh — why a session never asks twice** (`refresh_grant` and
  friends; the reference client's own bug class, fixed here the way its
  v2.1.206/211 fixed it):
  - **Proactive**: a stored grant inside the 300-second expiry skew — or,
    for a token living less than ten minutes, inside the second half of
    its life (`issued_at` is kept beside `expires_at`; a five-minute token
    was otherwise stale the moment it was minted, every request a renewal
    and every renewal a rotation) — refreshes *before* it goes over the
    wire — at connect
    (`connect_bearer`) and before every tool call (`refresh_if_stale` →
    `Transport::set_bearer`, the mid-session re-arm seam) — so the server
    never sees a dead token in the ordinary course.
  - **Reactive**: a 401 anyway (revocation, clock skew, a grant with no
    known expiry) gets **one forced refresh and one retry** — at connect
    and per call — before anyone is asked to re-authenticate.
  - **Classification is the contract** (`RefreshFailure`,
    `refresh_failure_kind`): only the AS's own structured verdict on a
    400/401 naming the **grant itself** — `invalid_grant`,
    `invalid_client`, `unauthorized_client`, `unsupported_grant_type`,
    `invalid_scope` — is **permanent**: the dead grant is *cleared* (kept,
    it would loop the failure into every request) and the server
    truthfully reads `needs authentication`. Everything else is
    **transient** — network failures, 5xx, 429, an unreadable body, and
    the errors that say nothing about the grant (`invalid_request`, an
    AS's own `temporarily_unavailable`, an error code nobody has heard of),
    which used to clear a grant that may have been perfectly good: the
    grant is kept
    untouched, the server reads `✘ failed (token refresh failed: …)` whose
    `Reconnect` retries — never needs-auth, which would walk the user into
    discarding a working refresh token over a blip.
  - **Rotation**: a returned `refresh_token` replaces the stored one
    (RFC 6749 §6's MUST — the AS may revoke the old one on rotation); an
    absent one keeps the old, never overwriting a live token with nothing.
    The refresh request carries `grant_type`/`refresh_token`/`client_id`
    (+ `client_secret` for a confidential client) and the RFC 8707
    `resource` — and **no scope** (it could only narrow the grant) and no
    PKCE (authorization-code only). The store is re-read before every
    refresh, so another process's newer grant is used instead of burning a
    rotated token — and the outcome is written back **only over the grant
    the refresh presented** (`settle_refresh`, a compare-and-swap on the
    refresh token): a grant "Clear authentication" deleted while the
    request was out stays deleted (the clear wins), and a newer grant a
    sign-in stored meanwhile stays and is what the caller gets, so a
    permanent rejection can never clear a grant it didn't reject.
  - **Single-flight, per server.** Serializing the store's *write* does not
    stop two threads presenting the same refresh token to the **network**,
    and that is the more expensive race: OAuth 2.1 §4.3.1 requires a
    rotating server to detect reuse and revoke the **whole family**, so the
    second presentation doesn't merely fail — it destroys the grant, and
    only the browser brings it back. Two subagents calling one server share
    the manager, so this is reachable in ordinary use (measured: 7 of 8
    concurrent refreshes were rejected as replays before the lock). Every
    refresh takes its server's lock, then **re-reads the store under it**:
    if the access token it found unusable is no longer the stored one,
    another thread already rotated the grant and its result is returned
    instead of a replay. Per server rather than global, so a slow
    authorization server can't hold up an unrelated one. And **per session
    too**: two sessions in different terminals share one store, and the
    replay is as fatal when the second presenter is another process, so the
    renewal also holds an exclusive `flock` on
    `mcp-auth.locks/{digest}.lock` across its whole token request (released
    on drop, and by the kernel if the process dies, so a crash never
    strands it). A second session waits for it — up to `REFRESH_LOCK_WAIT`,
    past the first one's token request — then re-reads and takes the grant
    that session minted.
  - **The store is one file for every server**, so its read-modify-write is
    serialized behind a process-wide lock **and** a `flock` on
    `mcp-auth.lock` (another session's write is waited for, never past a
    stuck one — a dropped rotation costs more than a raced one) and
    committed **write-then-rename**, through a temp name unique to the
    write so two processes saving at once never write into each other's
    file.
    Without the lock, two servers renewing at once (two subagents, or a tool
    call while the loop reconnects another) interleave read/read/write/write
    and drop one of the two rotated refresh tokens; the loser then presents
    an already-used token, which a compliant AS treats as a replay and
    answers by **revoking the whole family** — the browser flow again, for
    the exact reason the refresh exists. Without the rename, a crash
    mid-write leaves a truncated file that parses as *no* servers, silently
    unauthenticating every one of them at once.
  - Every refresh runs **off the tool thread, which goes on hearing the
    turn's `CancelToken`** — the transports' own contract, which anything
    blocking a turn's thread must obey. Run inline, a wedged token endpoint
    ate Esc for the whole 20 s HTTP timeout.
  - The 401's **`WWW-Authenticate` challenge is kept** on the server state
    and handed to the flow. Discovery runs blind without it: the challenge
    names the `resource_metadata` URL a server publishes off the well-known
    path, and the scope the resource actually wants.
- `manager` — the session-owned registry (`McpManager`, the
  `Arc<Mutex<…>>` sibling of `BackgroundRegistry`): holds each server's
  config + live state, connects them **concurrently on worker threads at
  startup** (never blocking the first frame), exposes `tool_specs` (the
  Chat Completions defs, as text, for those of every connected, enabled
  server's tools that the caller's allowlist admits — the `parameters` being
  `mcp::model_input_schema`'s repaired copy of the server's `inputSchema`,
  below), executes
  `call_tool` (wire name → server + tool via the connect-time map), and
  reports every state change on the loop's **MCP event channel** (a
  `tokio` unbounded sender — the file-search/clipboard worker pattern), so
  the UI is repainted the moment a server connects, fails, or finishes
  authenticating.

  A connect attempt **starts from nothing**: alongside dropping the old
  transport (which stops a stdio child), it clears the identity, the tools
  and the set-aside tools (`ServerState::drop_connection`, the one teardown
  a disable, a needs-auth refusal and a fresh connect share). Those are the
  *live* connection's facts — the protocol revision, the capabilities, the
  tool list the detail page shows — so a reconnect that never initializes
  must not leave the previous one's behind, under a red `✘ failed` that
  says the opposite. The model never saw them either way
  (`tool_specs`/`fingerprint`/`has_tools` all read `ServerState::offered`,
  which is empty unless `Connected`), so what this changes is only whether
  the page tells the truth while a server is down.

  **The other lists are read after the connect** (`catalogs.rs`): a server is
  connected once its tools are in, and its prompts, resources and skills follow
  on workers of their own (`Catalog`), each only if the server says that it has
  them, so a slow list holds up nothing. One that couldn't be read keeps what it
  had, and `/mcp` says why until it is read well again.

  `call_tool` guards the connection it runs on (`requests.rs`, shared by
  everything a server is asked). Calls to one server run beside each other
  (*Requests beside each other* above). A `401` tears down only **the connection
  the call went out on**
  (its generation): a reconnect that landed meanwhile is a newer one. And a
  call that finds its connection **dead** — a stdio server that exited, a
  legacy stream that ended (`Transport::is_alive`) — marks the server
  failed with the reason and **restarts it** at once (the stdio spec's
  "SHOULD restart"), telling the model to try again; it used to sit
  `✔ connected` over a dead pipe, every later call failing until the user
  reconnected by hand. At most once per 30 s (`RESTART_COOLDOWN`): a server
  that dies again that soon stays failed for a manual Reconnect, never a
  crash loop. **Clear authentication** reconnects a connected (or failed)
  server once the grant is gone, since the live connection still carried
  the old bearer and the server kept working on a login the page said was
  cleared.

## The tool integration

The backend follows the skills pattern:

- `LlmBackend::with_mcp(manager)` (gated on `tools_enabled`) attaches the
  manager, and the tool set ends with what `manager.tool_specs` makes. Past the
  window's budget those schemas stay out of the request, and `toolsearch`
  loads the ones a turn needs (`docs/tools/tool-search.md`). The set is
  assembled the first time the backend's tools are read, not as the
  handles attach (`assemble_tool_set`, `docs/performance/startup.md`), so it
  holds the servers' tools as they stood then: a change after the boundary
  took its fingerprint, just before the build, rebuilds the backend at the
  next `refresh_mcp`, as a change after the read does.
  Subagents carry it too (`SubagentConfig`) — a side agent queries a wiki
  exactly as the lead does.
- Beside the servers' tools go this app's own for what else they have, each
  pair offered only while a connected server has a use for it:
  `listmcpresources` and `readmcpresource` (`docs/extensions/mcp-resources.md`),
  `mcptaskoutput` and `mcptaskkill` (`docs/extensions/mcp-tasks.md`, never a
  subagent's). A server's skills join the `skill` tool's listing
  (`docs/extensions/mcp-skills.md`).
- The `spawn` execute closure routes `llm::mcp::reaches_a_server(&call.name)` —
  a server's tool, or one of those four — to `manager.run(call, &caller)` ahead
  of the `RealToolExecutor` fallthrough (the `is_task_tool`/`is_skill_tool`
  slot). The caller (`McpCaller`) is the agent it is for, the turn's cancel, the
  skills it has loaded, and where a server's word on a task goes.
- The offered set can change mid-session (a server connects late, a
  reconnect, a `/mcp` disable): the boundary re-checks a fingerprint of the
  offered tools — each wire name beside a digest of its description and
  schema, so a reconnect that changed only a schema (a stdio server's own
  dev loop) counts too — at every MCP event and turn start
  (`Session::refresh_mcp`, the `skills_attached` pattern) and rebuilds the
  backend only when it actually moved.
- **Display**: `llm::tools::display_name` maps a wire name to the
  `{server} - {tool} (MCP)` header; `summarize_call` returns the **raw
  arguments JSON** for an MCP call. That choice is what makes the record
  replayable: `ToolCall.args` *is* the verbatim arguments, so
  `context::context_messages` can replay the native `tool_calls` pair with
  the model's own JSON (`reconstruct_arguments` returns it; `wire_tool_name`
  inverts the display name), a `/resume` keeps it, and a validating provider
  never sees a placeholder `{}`. The **pretty** `key: "value"` form the
  header shows is derived at render time (`ui::tool`'s MCP branch), never
  stored — **in the model's own key order**, which is why `serde_json` is
  built with `preserve_order`: a schema's `repoName` was written before the
  long `question` it qualifies, and re-sorting the pair alphabetically buried
  the short argument under the long one.
- **Permission**: an MCP call asks first, like Claude Code. A fourth
  `PermissionKind::Mcp` rides the existing gate, shaped like the `bash`
  prompt — because it answers the same question, *what exactly is about to
  run?*:

  ```text
   Tool use

     Deepwiki - read_wiki_structure(repoName: "linuztx/flaredantic") (MCP)
     Get a list of documentation topics for a GitHub repository.

   Do you want to proceed?
   ❯ 1. Yes
     2. Yes, and don't ask again for Deepwiki - read_wiki_structure commands
        in ~/Codes/tests
     3. No

   Esc to cancel · Tab to amend
  ```

  The body is the call **as its cell will read it** — the display label, the
  arguments in the same `key: "value"` form, the ` (MCP)` marker closing it
  dim so the eye lands on the tool — over the **server's own description** of
  the tool, dim (`McpManager::tool_description` → the `approve_call`
  `describe` seam → `PermissionRequest::detail`, the `bash` description's
  slot). No `╌` frame: the pretty-printed JSON it replaced spent five rows
  re-punctuating two arguments, and pushed the options toward the screen
  bottom. Option 2 still remembers the **exact wire name** in the
  exact-command allowlist (`mcp__deepwiki__read_wiki_structure` — persisted
  in `permissions.json` like any exact rule) while *saying* the display
  label and the project the rule is kept for (`App::project_dir`, the
  footer's cwd, or after a `/worktree` or `/cd` switch within the repository
  the directory the run started in — the allowlist is per project). One asymmetry to know: a
  rejection's `User rejected Deepwiki - … (MCP)` text is **recorded** into
  the cell's output (nothing parses it), so a session resumed from before
  the capitalization shows its old lowercase text while the re-derived
  headers around it capitalize. `edit` mode still asks (a
  remote tool is not a file edit), `auto` mode sends an uncovered call to
  the **auto mode classifier** instead of the user — exactly as it does a
  `bash` command, and exactly as the reference feeds MCP calls to its
  auto-mode classifier (`mcpToolInputToAutoClassifierInput`): the classifier
  reads the tool named `{server} - {tool}`, the server's own description,
  and the arguments (`llm::classifier::classifier_request_prompt`'s MCP arm
  — the wire name alone would hide where the risk lives), all under the
  turn's truncated task context (the user request + the actions so far —
  `classifier::ClassifierContext`, `docs/tools/permissions.md`), the allowed call
  runs with the `Allowed by auto mode classifier` note on its record (shown
  in Ctrl+O; the quiet inline `Called {server}` line stays one line — see
  the rendering section below), a denial rejects red with the classifier's
  reason, and a classifier *failure* falls back to this prompt
  (`docs/tools/permissions.md`) — and `master` runs it unasked like everything
  else.

## Rendering — the collapsed inline cell vs the expanded transcript

**In the default view an MCP call is no cell of its own.** With `/settings`
**Verbose output** off — the default — every MCP call that ran joins the
**collapsed tool group** beside the reads, searches and shell commands around
it: `● Calling Deepwiki 2 times, reading 1 file…` over a `⎿  Deepwiki -
ask_question(repoName: "…")` row while the run goes on, one dim `Called
Deepwiki 2 times, read 1 file (ctrl+o to expand)` line once it is over, a
failed call counted `· 1 errored` (`docs/tools/tool-groups.md` *MCP calls*). A call
that never ran — refused, blocked, cut by Esc — still gets the loud red cell
below. What follows is the cell's own look: **Verbose output**'s, and an
agent session view's, which keeps a cell per call.

An MCP cell is recognised by its display name's ` (MCP)` suffix (pure —
survives a `/resume` with no extra record field). Inline it is deliberately
quiet; Ctrl+O carries the full story:

- **Running**: `● Calling {server}… (ctrl+o to expand)` — the blinking
  grey bullet, the hint dim on the header — **and nothing else**, unless the
  server runs the call as a task and says what it is doing
  (`docs/extensions/mcp-tasks.md`). It used to carry a `⎿ "{question}"` peek
  row; a fragment of one argument, wrapped at the width, says what the header
  already said and costs the row.
- **A batch**: when **every** queued call is MCP, the batch is one act and
  shows as one cell — `● Calling Deepwiki 2 times…`, `● Calling Deepwiki,
  Context7 4 times…` (`mcp::names::batch_label`: distinct servers in call
  order, the total when there is more than one) — in the live strip *and*
  above a permission prompt asking about one of its calls, where the
  per-call rendering used to stack a screenful of identical `⎿ Waiting…`
  cells in the rows the question needed. The count is the **batch's**: the
  resolved siblings are read back off the history (`ui::tool::
  mcp_batch_lines`), so a running batch's label doesn't count itself down.
  A mixed batch keeps the ordinary per-cell strip, `⎿ Waiting…` rows and all
  — and per-cell **commits**: its MCP cell is never held (`held_run_len`
  and the flush in `tool_commit_lines` share the one predicate — the call
  that runs *next* is a same-batch MCP call by name), because a cell held
  by one end of the mechanism and flushed by the other printed its
  `Called {server}` line twice (the reported mixed-batch duplicate: the
  bash sibling's commit re-emitted the deepwiki line that had already
  committed at its own ToolEnd).
- **Resolved ok**: the bullet-less dim two-tone
  `Called {server} (ctrl+o to expand)` line — the settled thinking line's
  shape (`summary_lines`), because what is left is a fact about the turn,
  not output to read. The result text never reaches inline scrollback;
  that is *why* the cell can collapse. The auto mode classifier's
  `⎿ Allowed by auto mode classifier` provenance row stays off it too
  (`ui::tool::tool_cell_lines` skips the note for exactly this cell): in
  auto mode **every** server call resolves noted, so the row doubled each
  deliberately-one-line cell into noise — the reported `Called vercel` +
  note pair — while a parallel run's aggregated line never carried it
  anyway; the note still closes the expanded Ctrl+O cell and rides the
  rollout, so the record that no human approved the call survives where
  the full story lives (`docs/tools/permissions.md`). What the user **answered
  the server** is another matter, and stays under the line: `⎿ User accepted
  “Deploy 2.4.1 to production?”` (`docs/extensions/mcp-elicitation.md`). A
  **parallel run**
  resolves to one such line for the whole run — `Called Deepwiki 2 times
  (ctrl+o to expand)` — because two lines saying `Called Deepwiki`
  describe the batch no better than one that counts it.
- **Failed**: the loud generic red cell (full header + error peek) — a
  failure must not whisper, and it ends the run it is part of (the ok cells
  before it commit as their own aggregated line, then the red cell).
- **Ctrl+O**: unchanged and per call — the full
  `● {server} - {tool} (MCP)({pretty args})` header over the complete output
  in the `⎿` gutter. The transcript is what *happened*; the inline line is
  what is left of it. A header that wide wraps with a **hanging indent**
  rather than aligning its continuation rows under the opening `(`
  (`TOOL_HEADER_ALIGN_SHARE` — past a third of the width the alignment costs
  more than it buys), so the arguments get the row instead of a ragged
  column — and when even the first argument does not fit beside the name
  (forty columns leave eight past `● Deepwiki - ask_question (MCP)(`), it
  spills to the continuation row **whole**, the `(` staying with the name,
  rather than hard-breaking as `(repoName` / `: "…"` (`docs/tools/tools.md`).

**How one line can be both**: the aggregation is a property of the
*history*, not of a live buffer, so scrollback and the resize repaint derive
it from the same place (invariant 3). It is Verbose output's alone: in the
default view every MCP call that ran is held by the open collapsed group and
committed in its line, so the run's hold below stands aside — the commit
path and the rebuild take the view, and a refused call mid-batch commits its
own cell without flushing again the calls the group's line holds
(`docs/tools/tool-groups.md` *MCP calls*). Every call of an announced batch
carries that batch's id (`ToolCall::batch`, stamped by `App::
start_tool_batch`, round-tripped through the rollout), and a **parallel MCP
run** is a maximal run of consecutive history cells that are MCP, resolved
ok, and share one id (`ui::tool::mcp_run`) — the id being what keeps two
*sequential* calls that merely landed next to each other from claiming they
ran in parallel. `conversation_lines` collapses each such run when it
repaints; `ui::tool_commit_lines` — the one builder every resolution commits
through — **holds** a call's line while the next call of its batch is about
to start, then writes the run's single line when it ends. Whatever ends the
run flushes it: its last call, a failure in the middle of it, an
interrupt. (A held run also holds the background-completion settle, so a
notice can never land inside one.) A subagent's calls carry no batch id: its
session view keeps a cell per call.

## The `/mcp` manager

The sixth composer-replacing picker (`app::McpMenu`, `ui::mcp_view`), and
deliberately the **hooks-menu twin** rather than a new shape: no text entry
— so the frame shows **no hardware cursor** while the menu is up (the
permission prompt's rule, `ui::cursor_visible`: a menu has nothing for one
to point at, and a kitty cursor animation blinks at whatever seat it picks
— the reported artifact under the bottom rule), the *seat* instead tracking
the highlighted `❯` row (`ui::layout`'s marker scan — and on a page with no
`❯` to track, the empty list or the tool detail, resting just past the
closing hint the way the Ctrl+O/Ctrl+D/`/resume` overlays do
(`overlay_cursor_seat`'s rule), never on the framing rule under it: the
far corner of the bottom rule is where an unconfigured `/mcp` used to send
a kitty cursor animation on every open, `docs/architecture/view-flow.md`; the Auth
page's `URL >` field and its client form are typed into, so their caret
comes back — the amend-field exception) — ↑/↓ (wrapping at the ends)/digits/Enter/Esc, a selection-centred
window with `↑ N more above` / `↓ N more below` overflow markers, working
mid-turn (the strip stays above it). Pages:

1. **Server list** — `Manage MCP servers` + `{n} servers`, the rows grouped
   under dim scope headings that name the config file
   (`Project MCPs ({root}/.mcp.json)`, `User MCPs (~/.alter-zero/mcp.json)`),
   each row `{name} · {glyph} {status}` (`✔ connected · 3 tools`,
   `△ needs authentication`, `◯ disabled`, `✘ failed`). The ` · `
   separators are **chrome, not status**, so they stay dim at every state
   (`MCP_ROW_SEPARATOR`) and only the glyph carries the state colour —
   riding it along with the glyph painted a connected row's first `·` green
   while the one before its tool count stayed dim, two colours of the same
   mark on one row. An empty list names both file paths — "why isn't my
   server here?" is its only question.
2. **Server detail** — the fact rows the state affords: `Status:`, `Auth:`
   (only when auth matters — the `auth_state` rule above), `Protocol:` (the
   revision the era detection settled — `2026-07-28` on a modern server,
   whatever `initialize` negotiated on a legacy one; hidden until the server
   has initialized), URL-or-command, `OAuth client:` (the id the sign-in
   presents, when one is in effect — one entered here, which outranks the
   entry's own, else the entry's; never a secret), config location, and when
   connected **what it offers, counted on one row** (below), then the actions:
   connected → `View tools` / `View resources` / `View prompts` / `View skills`
   (each when it has any, or its list couldn't be read) /
   `Re-authenticate` (when OAuth tokens exist) / `Clear authentication` /
   `Reconnect` / `Disable`; needs-auth → `Authenticate` / `Disable`;
   failed → `Re-authenticate` + `Clear authentication` (when tokens exist) /
   `Reconnect` / `Disable`; connecting → `Reconnect` / `Disable`; disabled →
   `Enable`; off (MCP off for the session, above) → `Disable`. Wherever a
   sign-in can be made and a client is in effect, a client row follows the
   sign-in rows: `Change OAuth client` — entered here, or the entry's own,
   whether its file spells the secret or not — and `Forget OAuth client`
   only for one entered here; an entry's own client is its file's to remove
   (`server_actions`' `client_actions`). With none in effect there is no
   client row: `Authenticate` already asks for a client whenever the
   provider will not register this app, so a `Set OAuth client` row would
   only have been a second way to the same form. When a fresh snapshot changes the list under the user the
   **selection follows its action**, not its index — a Reconnect turned the
   server `connecting…`, whose list was `[Disable]` alone, so a second Enter
   disabled the server and saved that — and a connecting server's first
   action is the harmless one. A remote server's `URL:` row is a link to
   its address, every wrapped row opening the whole URL, and a URL in a
   failed server's `Error:` reason is a link too (`docs/rendering/links.md`).

   **`Capabilities:     327 tools · 1 resource · 13 prompts · 1 skill`** is
   the one row for all of it (`ui::mcp_view`). There used to be the words of
   the server's capabilities, `prompts, resources, tools`, over a `Tools:` and a
   `Prompts:` row with a count each: three rows, of which the first said what
   the other two did, and a new row for every new kind. A kind is there once its
   list has something in it. Resource templates are counted only of a server
   that lists no resources (`3 resource templates`), since they name nothing to
   read yet. A skill that can't be loaded counts, and its page says why it
   can't. `tasks` has no number and stands last (`11 tools · tasks`).
3. **Tools list** — `Tools for {server}` over numbered tool names. The
   **resources**, the **prompts** and the **skills** have the same two pages, a
   list and one of it, each described on its own page
   (`docs/extensions/mcp-resources.md`, `docs/extensions/mcp-prompts.md`,
   `docs/extensions/mcp-skills.md`).
4. **Tool detail** — the tool name + server, `Tool name:` / `Full name:`
   (the wire `mcp__{server}__{tool}` the model actually calls),
   the description, and the `Parameters:` listing derived from the
   `input_schema` (`● {name} (required): {type} - {description}`).
5. **Authenticate** — `Authenticating with {server}…`: the flow shows the
   authorize URL under `Open this URL in your browser to authenticate (c
   to copy)` — `c` copies it via the `/copy` clipboard seam, and the URL is
   a real link — and **launches nothing**: it used to run `xdg-open`/`open`
   on the URL, which on a remote, container or headless machine either
   failed silently or opened a browser on the wrong machine, and a sign-in
   the user did not ask a browser for still popped one up. The URL on the
   page is the one way in, the `/login` device page's posture. It also
   offers the `URL >` paste-the-redirect fallback (a single-line field;
   paste routed to it while the page is up); the loopback callback
   resolves it from either side. A paste the flow turns away — not a
   redirect, or another attempt's — comes back as
   `McpEvent::AuthPasteRejected`, its reason red under the field, which
   takes another paste (`App::reject_mcp_auth_paste`; editing clears it).

   **The authorize URL is a real hyperlink**, as the `/login` sign-in
   pages' is (`docs/rendering/links.md`). It is far wider than any row — the PKCE
   challenge, the state, the encoded redirect and resource — so it always
   hard-breaks, and it used to be printed as plain rows: a terminal's own
   URL detection reads row text, so a click opened the first row's
   truncated URL and the rows under it were no links at all. Every row now
   carries the whole URL as its OSC 8 target, **verbatim**
   (`model_url_rows`): the click opens exactly what `c` copies and the
   browser was handed, whatever character the URL ends on. It keeps its
   accent and gains an underline; a URL inside a rejected paste's reason is
   linked the same way. `smoke.sh` Phase 149 reads the link off the raw
   byte stream against a stub server that demands OAuth.
   Esc backs out; a sign-in that succeeds lands as a toast + the server
   list re-sorting itself.

   **A sign-in that fails stays on its page.** The failure used to close
   the page and ride a one-row toast, cut at the terminal's width — and the
   reasons that matter are long (`token exchange failed: HTTP 400:
   invalid_grant: …`, a provider's own sentence, a help URL). The page now
   keeps it (`McpAuthView::failed`, `auth_failed_lines`): `Couldn't
   authenticate with {server}`, the reason whole and wrapped in the error
   colour, any URL in it a link, over `Enter to try again · Esc to go back`
   — the `/login` device page's rule, an explanation never closed away with
   the page it explains. `App::finish_mcp_auth(server, ok, detail)` says
   whether the open page took the failure, and the boundary toasts only what
   it did not: a success, or a failure whose page the user already left. No
   field, so no caret, and no sign-in left for Esc to cancel.

   **The client form.** When the sign-in ends asking for an OAuth client
   (`McpEvent::AuthNeedsClient`, *Pre-registered clients* above), or
   `Change OAuth client` has looked up the server's authorization server
   (below), the same page becomes a form
   (`McpAuthView::client` — `app::McpClientForm`, `client_form_lines`):

   ```
   OAuth client for calendar

   Issuer:        https://accounts.google.com
   Docs:          https://developers.google.com/identity/protocols/oauth2
   Redirect URI:  http://localhost:8976/callback

   Callback port > 8976
   Client ID     > 123.apps.googleusercontent.com
   Client secret > ••••••••••••••

   Tab to switch fields · Enter to continue · Esc to go back
   ```

   The page states **facts and fields, nothing else**. MCP returns no
   description of a provider, so the form invents none: no sentence about
   why a client is needed, no pointer to one provider's console. The facts
   are the **issuer**, as discovery gave it but with any user name or
   password left out (`mcp::issuer_display` — so
   `https://accounts.google.com@evil.example` reads `https://evil.example/`,
   the host a secret typed here would go to; `McpClientForm::issuer`,
   the row omitted when no issuer is known), and right under
   it, one block with it, the **redirect URI** to register — before the
   fields, since it is what the user needs while creating the client. The
   redirect URI **follows the port as it is typed**; while the port is no
   port the row says so rather than showing an address that would not be
   used. Each sits beside its label where the row holds both and under it
   otherwise, so a narrow terminal never breaks an address beside a label.
   When the form is back, the sign-in's own reason comes first, in the
   error colour, a blank row above the issuer.

   Between the two sits the one thing a server says about itself: its
   **documentation link**, the authorization server's
   `service_documentation` (RFC 8414), else the resource's
   `resource_documentation` (RFC 9728), read at discovery
   (`AuthServerMeta::documentation`, `documentation_link`) and carried on
   the request. It is shown as its own link — the URL alone under `Docs:`,
   linked verbatim like the authorize URL, never a label of our own — and
   kept only as an `http(s)` URL with a host, no user name or password, and
   no longer than a hyperlink carries (`links::HYPERLINK_URI_MAX_BYTES`);
   anything else is dropped without a word.

   **The server's page looks the authorization server up first.** `Change
   OAuth client` puts the auth page on one plain status line (`Looking up
   the authorization server…`, nothing about the provider, no caret, no
   paste) and returns `McpOp::LookUpAuthClient`;
   `McpManager::look_up_client` runs discovery on a worker — the sign-in's
   own, so Esc calls it off and a sign-in supersedes it — and answers with
   `McpEvent::ClientForm`, which opens the form (`App::ask_mcp_client`)
   under the issuer and the documentation link discovery found, over the
   client in effect (`oauth::client_lookup`, `client_request_for`). Nothing
   is registered and no URL is shown, whatever the server could register
   itself; a page the user has left says nothing. A lookup that fails lands
   on the failed page like a sign-in, and that page's Enter repeats the
   lookup — never a sign-in, which would sign in to a server that registers
   clients itself instead of opening the form (`McpAuthView::lookup` stays
   set on it).

   The fields sit in page order — port, id, secret — with the caret
   starting on the first one still to give: the id, or the secret when the
   form opens over a client already on hand. **Tab and ↑/↓** walk them
   (wrapping), **Enter** moves on and submits from the last, the `/secrets`
   form's rule, so the common path is the id, Enter, the secret, Enter, with
   the prefilled port out of the way above. The id and the port are
   `textarea::TextArea`s, edited at their caret — **←/→, Home, End and
   Delete** move and delete there — while the secret, a `SecretValue`, has
   no caret to move. **Ctrl+U** empties the focused field. There is no
   copy key: the redirect URI is short and shown whole, to select or type,
   and a form whose every letter is text has no `c` to give it — the
   modified key it once had, Ctrl+Y, is readline's paste. The id takes 512
   characters, the secret 4096 and the port five digits. A paste drops its
   control characters and is trimmed — a console's copy button brings a
   line break along — and lands at the id's caret or the secret's end,
   while a pasted port **replaces** the field's value: a form opened on 8976
   and a pasted 12798 used to become 89761. The **secret is optional** (a
   public client has none) and drawn only as a mask, one mark a character:
   the page's rows can flow into scrollback as text, so the value never
   reaches a `Line`. An empty secret field says what leaving it empty means
   — `optional — leave empty if the client has none`, or `unchanged — type
   to replace it` over a secret kept for the very client the fields name
   (`McpClientForm::keeps_secret`): the client the form opened over, while
   its id is still the one typed. A form back because the client was turned
   away offers no secret as kept, the refused one included, so its empty
   field saves the client with none; one opened with `Change OAuth client`
   keeps the kept secret. A submit that can't go says why under the fields
   and puts the caret in the field at fault (no id, an id with a space in
   it, a port that is no port from 1 to 65535).

   Submitting returns `McpOp::SaveAuthClient` and puts the page back to
   `Authenticating with {server}…`, waiting on the sign-in the boundary
   starts once the client is kept. **Esc** returns to the server's page and
   cancels nothing: the sign-in that asked has ended. A request whose page
   is no longer open is said in a toast, in `AuthError`'s own words for
   where no page can ask — both ways to give the sign-in a client.

   When a sign-in asks for the secret of the client a server's **entry
   names**, the form asks for that alone (`fixed_client_id`): the id is
   shown, not a field, the port is the entry's, and Tab has nowhere to go;
   the redirect URI shows only where the entry pins a port, since a client
   that takes any free port has no address to show.

   **The whole form over the entry's own client** is what `Change OAuth
   client` opens where that client is in effect: prefilled with the entry's
   id and its exact port, empty where the entry takes any free port. The
   form decides from its fields, as they are typed, which client it
   describes (`McpClientForm::describes_entry_client`, over the request's
   `McpEntryClient`). The entry's id on the entry's port — both empty
   counting as equal — is **the entry's own client**: its redirect row
   shows the entry's registered redirect (`registered_redirect_uri`, no row
   where it takes any free port), and a submit keeps at most a typed secret,
   as its secret-only record; nothing typed keeps nothing, and the entry's
   `callbackUrl` and port stay in effect. Anything else is **an entered
   client**, whose port is required and whose redirect row is
   `http://localhost:{port}/callback` — the entry's id on another port
   included, which may go on using the file's secret when its secret field
   is left on `unchanged`. So the redirect row always shows exactly what
   the next sign-in will send. An unedited `Change OAuth client` over a
   plugin's own client used to keep an entered copy of it with no
   `callbackUrl`, and the next sign-in sent
   `http://localhost:{port}/callback` in place of the redirect the client
   registered.

   The caret's seat is the focused field's row, **found** by its prompt in
   the page the paint builds, at the column the builder reports
   (`mcp_view::client_caret`, shared with `client_field_row` so the two
   cannot disagree); a value wider than its room shows the part around its
   caret (`mcp_view::field_window`, one pass over the graphemes): the end
   while the caret is near the end, the start while it is near the start,
   else a window ending at the caret. Like every page here it hugs its rules and flows rather
   than clips on a short terminal. `smoke.sh` Phase 163 drives all of it on
   the real binary against a stub authorization server that registers no
   clients.

   **One sign-in at a time, and each knows whether it still is the one.**
   The manager keeps the running flow as an `AuthFlow` with an id; a second
   Authenticate cancels the first and installs its own. The old flow, when
   it ends, clears only its own entry: it used to clear whatever was
   installed — the *new* flow's paste channel and cancel token, so the new
   page's paste went nowhere and its Esc stopped nothing — and reported
   `cancelled` as a red failure that closed the new page. A flow that ends
   cancelled (Esc) or superseded reports nothing but a snapshot refresh,
   and `App::finish_mcp_auth` closes only the page of the server whose flow
   finished. `oauth::run_auth_flow` hands the URL to its `AuthProgress`
   and nothing else, so a test signs in by approving from `on_url`, as a
   user opening the link would.

### Where the colour goes

The twin borrows the `/hooks` frame but **not** its flat white titles, and
the difference is the shape of the thing: `/hooks` is a browser you read
top-down, while this is a *walk* four pages deep, so the headline is the one
row that answers "where am I?" — and it has to be the row the eye lands on
first. Three rules, all of them `MCP_*` consts in `ui/theme.rs`:

- **Every page's headline wears the pages' one title dress** — bold, washed
  in the active theme's banner gradient (`ui::header::page_title_line`,
  `docs/rendering/theme.md`) — `Manage MCP servers`, `Deepwiki MCP Server`,
  `Tools for deepwiki`, `ask_question`, `Authenticating with deepwiki…`.
- **A headline capitalises the name** — `deepwiki` → `Deepwiki MCP Server`
  (`mcp::capitalize_server`, the one spelling of the helper). A config key
  is lower-case by convention, which reads as a typo the moment it opens a
  sentence — and the rule now covers **every tool-cell surface** too: the
  `● Deepwiki - ask_question (MCP)(…)` header, the `Calling`/`Called`
  lines (via `batch_label`), and the permission prompt's label
  (`permission::mcp_display_label`). Everywhere the name is an *identity*
  rather than a headline (the `/mcp` list rows, `Tools for …`, the
  `Tool name:`/`Full name:` values, the wire name, the stored
  `ToolCall::name`, the rule keys, the classifier's model-facing prompt) it
  stays verbatim, because those are strings the user — or the replay — has
  to match against a file or a tool call.
- **Every field label on both detail pages is bright, and values are quiet
  by default** (`mcp_detail_label_color()` / `mcp_detail_value_color()`). The
  labels are the column the eye runs *down*; the value is what it stops on
  once it has found its row, so a page of white values had nothing to scan
  by. Addresses, paths, protocol revisions, counts, a tool's wire name, a
  parameter's type and `(required)` — all quiet.

Two exceptions, one per page, and both are the same rule: *the value that is
itself the answer keeps the light*. The page **headline** wears the title
dress every page shares, the `/hooks` browser's included: both menus are
walks several levels deep, and the headline is the row that answers "where
am I?".

- On the **server page** (`mcp_detail_state_color()`) that is `Status:`,
  `Auth:` and `Capabilities:` — "is this working, and what can it do?" —
  while `Protocol:`, `URL:`/`Command:` and `Config location:` go
  quiet. The two *state* rows are drawn two-tone: **the glyph keeps its
  state's colour over white words**, because the glyph is the one thing on
  the row that still has to shout when a server is failing, and a flatly
  white row would launder `✘ failed` into something calm. `Status:` also
  drops the tool count `status_line()` appends for the list — the
  `Capabilities:` row below already says it, and a page that says it twice
  has a duplicate on it. A list that couldn't be read has a row of its own
  under that one, `Prompts:          Couldn't load: …`, in the error colour.
- On the **tool page** it is the description (`mcp_description_color()`), and
  it gets a tone of its own: **half white**, a step down from the label
  announcing it and a clear step up from the schema prose below. It is the
  one paragraph on the page written *for* a reader rather than derived from
  a schema, so it must not read as boilerplate — but full white made it
  shout over the labels organising the page. The parameter listing keeps the
  default split, with `● name` bright as a label (it is one) and everything
  it introduces dim.

The tool page's field rows also drop the `MCP_FIELD_COL` pad for a single
space (`MCP_TOOL_FIELD_GAP`) — its two labels are the same width, so they
line up on their own and the value sits where the eye already is instead of
across an 18-column gulf. A wrapped parameter hangs under its own name
(`MCP_PARAM_BULLET` / `MCP_PARAM_INDENT`, the same width) and its
continuation rows are dim throughout: only the row that actually carries the
name lights it.

Both pages, annotated:

```text
────────────────────────────────────────────────────────────────
  Context7 MCP Server              ← cyan, name capitalised

  Status:           ✔ connected    ← label white, ✔ green, words white
  Auth:             ✔ authenticated    (and no tool count here)
  Protocol:         2026-07-28     ← label white, value dim
  URL:              https://…      ← label white, value dim
  Config location:  ~/.alter-…     ← label white, value dim
  Capabilities:     2 tools · 4 …  ← label white, value WHITE
────────────────────────────────────────────────────────────────
  ask_question                     ← cyan
  deepwiki                         ← dim

  Tool name: ask_question          ← label white, value dim, one space
  Full name: mcp__deepwiki__ask…   ← label white, value dim

  Description:                     ← white
  Ask any question about a GitHub  ← HALF white (the tool's own prose)
  repository…

  Parameters:                      ← white
    ● repoName (required): unknown ← "● repoName" white, the rest dim
      - GitHub repository or list… ← dim (a continuation carries no name)

  Esc to go back                   ← dim
────────────────────────────────────────────────────────────────
```

A page taller than the terminal — a real `query-docs` description plus its
parameter prose easily is — used to clip at the **bottom**, losing the hint
and the closing rule with no sign there was more. It now renders
**bottom-anchored** and its skipped top **flows into the terminal's real
scrollback** directly above the region, so the whole page reads via the
terminal's own scrolling and the interactive tail stays put; navigating away
or closing purge-rebuilds so no stale page text survives
(`docs/architecture/view-flow.md`).

Ops dispatch as `Action::McpOp(op)` to `tui::mcp::Session::apply_mcp_op`,
which runs connection work on worker threads and persists disabled state
via the user-file read-modify-write; every completion reports on the MCP
event channel, which re-injects the snapshot (`App::update_mcp_snapshot`) and
schedules a frame — the picker is always looking at live state, and a
pending row shows `… connecting` until its thread reports.

The list follows the highlighted server by name when rows move. A detail
page, including sign-in, stays open across status changes only while the
name, scope, source file and configuration still match. Removing the server
or replacing its declaration returns to the list and drops any sign-in
form, even when the list becomes empty.

## Plugin servers

An enabled plugin's MCP servers (`docs/extensions/plugins.md`) are a third scope,
`McpScope::Plugin` (`Plugin MCPs` in `/mcp`), declared after the project's
and the user's — a name either already uses stays theirs. They are held for
the review like a project's (`docs/config/config-review.md`), and because a plugin
can be installed, turned off or removed mid-session, the manager takes a new
set live: `McpManager::set_plugin_servers` stops the ones no longer declared,
keeps an unchanged one's connection, and adds the new ones, held or
connecting. A stdio entry may name its own `cwd` (a plugin's server runs
from its plugin's directory). An Agent Plugins entry is `literal`: its
`${PLUGIN_ROOT}`/`${PLUGIN_DATA}` were expanded once when the file was read,
and nothing else in it is expanded at connect time — the spec's rule — while
a Claude Code plugin's `.mcp.json` keeps `${VAR}` expansion as the user's
file does. A plugin's remote server may not reference the providers' key
variables, a project's rule.

## What a server says of itself

**A server that says a list changed is asked for it again.** A
`notifications/tools/list_changed` reaches the manager from wherever the
transport reads the server (`Transport::listen`, a `ServerEar` each
connect registers): a stdio server's reader and a legacy SSE stream
see every message whether or not a call waits, and a streamable-HTTP
response stream hands over any notification it carries. A server whose
capabilities promise changes (`tools.listChanged` and its like for prompts and
resources) is also asked for them, since a modern one MUST NOT send what it
was not asked for: on stdio a `subscriptions/listen` naming them is written once
and never waited on; over streamable HTTP the change stream is held open — the
`subscriptions/listen` response stream on a modern server, the optional GET
stream on an earlier one, which is opened whatever that server promises, since
it may put its questions there. It is reopened when it ends with a growing
pause, given up on for a server that offers none (400/401/403/404/405, or an
answer that isn't an event stream) or fails every opening in a row, reads each
reopening's bearer and session off the connection as the last request left
them, and stops with the transport.

**What was said while it was shut is lost**, so every list is read once more
(`Unheard`, `transport/http.rs`):

- **Once a stream lasts again**, which is two seconds. A server that closes each
  at once would be asked for its lists at every one, and the asking is itself a
  request that has the stream opened again.
- **At most every five minutes for a stream that was only cut** (`RELIST_PAUSE`).
  A proxy cuts an idle one every minute, day and night. A cut in between is made
  up for when the five minutes are over. A server that gave no stream for a time,
  for it was down or the session was gone, isn't waited for: it may have come back
  with other tools.
- **Not for a cut where the server never promised to say what changes.** It said
  nothing there was to miss.
- **One last time when it stops offering a stream.** It was heard until then.

The manager reads the list again on a worker (`catalogs.rs`) — never on the
thread that heard of it, and never under the manager lock — coalescing a burst
of notifications into one reading plus one more for any that arrived while it
ran, and keeping the old list if the reading fails. The four lists (`Catalog`)
are read each on its own; `resources/list_changed` covers the skills as well,
which have no notification of theirs. Fresh tools replace what the model is
offered, the boundary re-attaches the backend when the set moved, and the
change reaches the next request. The ear holds the manager weakly: the
transport lives inside the manager. Whatever drops the connection (a quit, a
disable, a reconnect) cancels its readings first
(`ServerState::take_transport`), so a server that never answers one is still
stopped.

**A server's instructions reach the model.** They are the spec's hint for how a
server is meant to be used, and ride the `<system-reminder>` at its **end**
(`mcp::instructions_section`, the reference client's shape: `# MCP Server
Instructions` over one `## {server}` part each), built at the boundary by
`sync_listings` from `McpManager::instructions` and re-rendered on every MCP
event, so a server that connects after the first frame is in the next
turn's context. Only a connected server the model can use contributes — one
with a tool it is offered, or a resource it can read; with **Tools** off there
is neither, so none ride — in name order so the reminder holds still
across reconnects, each cut at `MAX_INSTRUCTIONS_CHARS` (4,096). At the
end, because servers come and go and only what follows a changed section
re-renders into the prompt cache. Only the list of the tools' names
`toolsearch` loads follows them, when the schemas defer: it changes more
often still (`docs/tools/tool-search.md` *The listing*). The text is the server's, so it is held
inside its part: every line that starts with a heading's `#`s is pushed two
levels down — inside a code fence too, since a reader of the raw text can't
tell a fenced `# …` from a section, while a `#` comment stays a comment —
and a fence left open is closed, so no server can open a section of its own
or pose as another server's. A subagent's briefing carries the parts of the
servers whose tools its type may call (`briefing_for`, its `tools:`
allowlist), since the lead's reminder never reaches its fresh context.
`/context` counts the section as **MCP instructions**, one part per server
(`docs/context/context-usage.md`).

## What stays out

- **Sampling and roots.** The first lets a server use the user's model, the
  second asks which directories it may look at. Both are deprecated as of
  2026-07-28, the app declares neither, and a server that asks anyway gets a
  refusal that names what it asked for: the call ends red and the turn goes on.
- **Logging, completion and progress.** A server's `notifications/message` (also
  deprecated) and `notifications/progress` are dropped, and the arguments of a
  prompt are typed without the server's suggestions.
- **Response caching.** `ttlMs` and `cacheScope` are let through and nothing is
  kept by them.
- **CIMD client registration.** We are not a hosted client with an `https`
  client id; DCR, deprecated but retained, is our registration path.
- **WebSocket.** The spec defines stdio and Streamable HTTP (and the legacy
  HTTP+SSE this client also speaks). Claude Code's `"type": "ws"` is its own
  extension, which an entry here reports as an unsupported transport rather than
  dropping silently.

The dummy backend scripts no MCP scenario — the manager is real I/O end to end;
the smoke suite drives `/mcp` against scripted servers instead.

## Testing

The pure halves are unit-tested as usual (the naming contract, the argument
pretty-printers, the `_meta`/discover/negotiation shapes, the refresh
classification, every cell/prompt/aggregation rendering, the
commit-vs-repaint agreement, the client form's fields, keys and caret,
which client its fields describe, the record a submit keeps and the login
it removes — `client_to_keep`, `record_entered_client`,
`forget_entered_record`, pure over the store's contents), and the sign-in's
client choice against an authorization server that registers no clients,
refuses a registration, or turns a client away at the exchange — each
ending on the request the form is built over — beside the lookup, the
precedence of an entered client over the entry's, and an unedited form
over the entry's own client that keeps its `callbackUrl`. The rest of the
boundary runs against in-process fixtures:
a modern stdio server (discover-first), a legacy one (the -32601 fallback),
a strict modern HTTP server that *rejects* requests missing the 2026-07-28
request metadata (so a green connect proves we send it), a `-32022`
negotiation server, and an OAuth pair — an MCP endpoint demanding
`tok-{n}` beside a scripted token endpoint — driving the whole refresh
matrix (mid-session 401 → refresh → retry with the server never leaving
Connected; proactive pre-call refresh with **zero** 401s seen; connect-time
refresh; `invalid_grant` → cleared grant + needs-auth; a 503 → grant kept +
`✘ failed`, never needs-auth), and a server and an authorization server
each **behind a gateway that answers any request naming no client with a
`403` web page** — so a green connect, call, sign-in and renewal through
them prove every request carries the `User-Agent`, whichever request it
is. The same scripted server puts a gateway's `502`/`503` page, or a
connection closed without a word, in the place of any answer it is told
to, which is how a connect's retries are counted request by request. The
default view's folding of the calls into the collapsed tool group is tested
with the group (`docs/tools/tool-groups.md` *Testing*), and `smoke.sh` Phase 178
drives it end to end: a stub provider's calls answered by a scripted stdio
server, folded into one line, and the same turn under **Verbose output**,
which keeps every call's own look. What a server offers beside its tools, what
it asks of the user and the calls it keeps as tasks are tested as their own pages
say (*Testing* in `docs/extensions/mcp-prompts.md`, `mcp-resources.md`,
`mcp-skills.md`, `mcp-elicitation.md` and `mcp-tasks.md`). What
those can't prove — that a real server's tools, descriptions and parallel
batches come out looking right — lives in **`tests/live_mcp.rs`**, `#[ignore]`d
like every other live test:

```sh
# two public servers' prompts, listed and loaded (no key needed)
cargo test --test live_mcp prompts -- --ignored --nocapture
# two public servers' skills, listed, checked and loaded (no key needed)
cargo test --test live_mcp skills -- --ignored --nocapture
# the public DeepWiki server only (no key needed)
cargo test --test live_mcp -- --ignored --nocapture live_deepwiki_tool_descriptions
# a real server behind such a gateway: it asks for a sign-in, and the
# sign-in's discovery finds its authorization server (no key needed)
cargo test --test live_mcp -- --ignored --nocapture live_a_server_behind_a_gateway
# the whole round trip: a real model issuing a real parallel batch
OPENROUTER_API_KEY=sk-or-… cargo test --test live_mcp -- --ignored --nocapture
```

The last one folds the turn's real `StreamEvent`s into `App` the way
`tui::stream` does and asserts on the lines a terminal would show: the strip's
one `● Calling Deepwiki 2 times…` cell, the single committed
`Called Deepwiki 2 times`, and the per-call Ctrl+O headers with the model's own
argument order.
