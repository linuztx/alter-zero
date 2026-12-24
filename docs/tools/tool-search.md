# Tool search — deferred tools, loaded when the model needs them

**Not built yet:** the frozen listing and its notes (*The listing*),
`mcp.json`'s per-server `defer` (*When tools defer*), and on screen the
`/mcp` page's deferral line and the `toolsearch` cell folding into its
group (*On screen*).

Every request carries every offered tool's full schema
(`LlmBackend::assemble_tool_set`), so a session with big MCP servers pays for
all of them on every round, whether the turn touches them or not. **Tool
search** keeps the schemas of tools a turn rarely needs out of the request:
the model sees their names in the `<system-reminder>`, grouped by server, and
loads the few it needs with one `toolsearch` call. Some built-in tools defer
too, without a search, where the wire can load a tool itself: the ten
companions (`bashsend`, `agentsend`, `tasklist`, …) are loaded by their
parent's own result, at the moment they become usable. `imagegen` and
`askuserquestion` defer there as well, each loaded by a skill that names it
or by a search.

## What it saves

One request's tokens:

| the session offers | nothing deferred | MCP tools deferred | the companions too |
| --- | --- | --- | --- |
| the built-in tools alone | 3,491 | 3,491 (nothing to defer) | 2,586 (−26%) |
| and 133 MCP tools, on the Anthropic or Responses wire | 22,002 | 4,232 (−81%) | 3,178 (−86%) |
| and 133 MCP tools, on a generic wire | 22,002 | 4,304 (−80%) | 4,304 (the companions stay loaded) |

Measured on `alter-zero -p` built at `d63a94e`, with 133 GitHub- and
Linear-style MCP tools, as o200k token counts of each request body. A
loopback stand-in captured the generic wire's requests with **Tool search**
`off` and `on`. The native rows are the generic request without `toolcall`;
for the companions, without their ten schemas and with a `builtin` line in
the listing (and, with no MCP tools, with `toolsearch` and the listing's
header too). The figures count what the model reads: on Anthropic the
deferred definitions still travel in `tools`, outside the prompt until
loaded. A provider's own count differs with its tokenizer and template; the
proportions hold. A run with someone to answer also offers
`askuserquestion`: 443 tokens more wherever it stays loaded, and 25 where the
companions defer, for its name and the sentence that says when to load it.

- The MCP schemas are 18,513 tokens, 84% of that request. On a 32k-token
  local model they fill 56% of the window before the first message; the
  listing and the two tools that replace them fill 2.5%.
- Of the 2,769 tokens of built-in schemas, the companions are 1,096 (40%).
  With no MCP tools, `toolsearch` and a one-line listing (181 tokens) come
  in with their deferral.
- The price: the first use of a deferred MCP tool costs one more model round
  (its `toolsearch`), and on a generic wire its calls go through `toolcall`.
- Loading a companion costs no round at all.

## How the harnesses do it

| harness | the model sees, of a deferred tool | it loads one with | it calls one | wires |
| --- | --- | --- | --- | --- |
| codex | the name of its deferred namespace | `tool_search`, run by the client: BM25, 8 results | directly | Responses |
| Hermes Agent | its name, or its server's, in `tool_search`'s description, under a budget | `tool_search`, then `tool_describe` | through `tool_call`, unwrapped before policy | all |
| opencode | nothing: one `execute` tool runs JavaScript with a `search()` global | `search()` in the script, field-weighted BM25 | from the script | all |
| Claude Code | its name, in a system reminder | `ToolSearch`: `select:` names, keywords, `+term` | directly (`tool_reference`) | Anthropic |

Only Hermes's both works on every wire alter-zero speaks and keeps every call
visible to the permission gate and the hooks as the tool it really is.
codex's is the cleanest where it applies, but it applies on one wire of five.
opencode's puts every call inside a script the model writes, so a call is no
longer a tool call of its own, and the script runs with no execution limits
by default.

The design takes:

- from **Hermes**:
  - a tool list that holds still from request to request;
  - on the wires with no native loading, one stable `toolcall` entry,
    unwrapped before the gate and the hooks;
  - a budget for the listing;
- from **Claude Code**:
  - the listing as names grouped by server in the reminder, about 4 tokens
    a name;
  - one search tool that takes exact names (`select:`), keywords or a
    required word (`+github`);
- from **codex**: the provider's own loading where it has one, so a loaded
  tool is called directly. That is `tool_search_output` on Responses and
  Anthropic's `tool_reference`;
- from **opencode**: field-weighted BM25 (name 3, server 2, description 1);
- **new here**:
  - MCP tools defer only past a budget;
  - the built-in companions load from their parent's result.

## The contract

### The listing

The reminder (`reminder::reminder_message`) gains one section, its last:
right after the MCP servers' instructions (`mcp::instructions_section`), so
the tools' names follow their servers' own words on how to use them. It
changes more often than they do — a server's `tools/list_changed`, the
**Tool search** row, a window learned late — and only what follows a changed
section re-renders into the prompt cache. The section is a header, then one
line per group: `builtin` first, then each server in name order.

```
The following tools are deferred: their schemas are not loaded. Call
toolsearch with "select:<name>[,<name>…]" or keywords to load one before
calling it. A loaded tool stays loaded in later turns. When you are blocked
on a decision that is the user's to make, load askuserquestion and ask. An MCP
tool's full name is its line's prefix, then its name.

builtin: agentkill, agentlist, agentoutput, agentsend, askuserquestion, …
mcp__github__: add_issue_comment, create_issue, create_pull_request, …
mcp__linear__: create_issue, list_issues, update_issue, …
```

- **One spelling.** A server's line opens on the prefix its tools' names
  share, so the listing spells a tool as a call does. It used to open on
  the server's name (`github: create_issue, …`), with the header saying how
  to build the full one. Once the header also said that a load lasts, the
  model loaded the tools that go together in its first reply, and often
  asked for them both ways: `select:mcp__vercel__get_domain_price,…`, then
  `select:get_domain_price,…`. That was 26 of 60 first replies on Chat
  Completions, and 1 of 60 with the prefix; on Messages with thinking off,
  18 of 24 and then 5. Every name spelled in full costs twice the tokens and
  had the model load one tool at a time: 33 of 40 third turns searched,
  against 4 (*Loaded once* has the sessions).
- **Only what it names.** The sentence on `askuserquestion` is there when the
  listing names that tool (*Built-in tools*), and the one on MCP names when it
  names a server's (`tool_search::listing_header`).
- **Size.** About 4 tokens a name, and 5 a server for its prefix: 133 MCP
  tools of two servers list in about 650 tokens.
- **Budget.** The listing gets the smaller of 4,000 tokens and 5% of the
  context window (Hermes's budget). When the names don't fit, the largest
  server shrinks to one line, its name, tool count and a search hint
  (`mcp__github__: 98 tools — toolsearch "+github …"`). Then the next
  largest shrinks, and so on until the listing fits.
- **Re-rendered with its siblings.** `Session::sync_listings` reads the
  section from the backend that left the tools out
  (`ReplySource::deferred_tool_listing`), so it names exactly what the
  request lacks, and renders it again whenever it renders the skills, the
  agent types and the servers' instructions. A server that connects
  mid-session rewrites the prefix from the reminder on, as its
  instructions, and before tool search its schemas, already did.
- **Frozen (not built yet).** The section is rendered when the session's
  first request is built. It is re-rendered only where the prefix is rebuilt
  anyway: compaction, `/clear`, `/resume`, a model switch.
- **Later changes ride a note (not built yet).** A server connecting after
  the first request, a `tools/list_changed` or a server going away appends
  one note to `history` at the frontier, wrapped in a `<system-reminder>`,
  the shape a hook's additional context already takes
  (`docs/extensions/hooks.md`). It reads
  `Deferred tools now available: mcp__github__: create_gist, …` or
  `No longer available: …`.
  - The summarizer never reads the note (`reminder::is_reminder`).
  - The next rebuild folds the change into the section.

### `toolsearch`

```json
{"query": "select:mcp__github__create_issue,mcp__github__get_issue"}
{"query": "github pull request review"}
{"query": "+linear issue", "max_results": 3}
```

**`query`** (required) takes one of three forms:

- `select:` and comma-separated names loads exactly those. A short name
  resolves when only one server has it; otherwise the full names are given
  back to choose from.
- Plain words are keywords, ranked by BM25 over the name, the server and the
  description, weighted 3, 2 and 1.
- A `+word` must appear in the tool's name, which is how a search keeps to
  one server.

**`max_results`** defaults to 5.

**The result:**

- It loads what it names, by the wire's own mechanism (*Per wire*), and says
  in one line how many tools that was.
- It loads a tool once: one the context already holds is named instead, and
  told to be called (*Loaded once*).
- A name `select:` doesn't know is answered with the nearest names, the
  tools its words rank highest; a keyword search that loads nothing points
  back at the listing. On Anthropic a note beside a load is dropped
  (*Per wire*).
- Nothing runs, so nothing asks permission: the `skill` tool's rule.

The wire name is one lowercase word and the cell's name is CamelCase
(`ToolSearch`), the task tools' convention.

### Loaded once

A loaded tool stays loaded for as long as its result is in the context, in
later turns too. That holds on every wire: the Messages API "expands
`tool_reference` blocks throughout the conversation history, so Claude can
reuse discovered tools in later turns without re-searching", OpenAI's guide
says of a client's search that "you don't need to load them again"
(*Sources*), and on a generic wire the schema is text in the conversation.

Nothing told the model so. The listing rides in every request, and it said of
every tool that its schema was not loaded and that a search came before
calling it. So a model asked for a domain's price, and a turn later for
another one's price and availability, searched for both tools though it held
the first. A repeat costs a round when that is all the search was for, and
the schema again either way: a generic wire's text is appended a second time,
and the Messages API expands every reference, a repeated one too (one
500-token schema referenced twice counts twice).

So the model is told, in the two places it reads, as the `skill` tool tells
it (`docs/extensions/skills.md` *Load once while the instructions remain in
context*). The answer that loads says so on a line after its schemas:

```text
This tool is now loaded and stays in context. Call it whenever you need it, in later turns too; do not load it again.
```

The line names no wire's way to call a tool, so Responses forwards it as it
does a note (*A search's answer, natively*). Messages can't take it: the API
refuses text inside a result that references tools (*Answered*), and text
beside one, though accepted, is what Anthropic names first among the causes of
an empty reply (`docs/llm/unfinished-replies.md`), so no search sends any. So
the listing's header says it as well: `A loaded tool stays loaded in later
turns.`

And the executor holds it (`tool_search::LoadedTools`). A search for tools
the context holds loads none of them, on any wire:

```text
mcp__vercel__get_domain_price is already loaded. Call it; do not load it again.
```

- **A mixed search loads what is missing** and names the rest on that line,
  after its schemas. On Messages the references say what loaded, and the
  line is dropped with the other notes beside a load.
- **The set is the context's.** When a round's reply asks for a search, it is
  read off the messages of the request that round answered
  (`LoadedTools::from_messages`): the tools the `toolsearch` results in them
  carry the schema of. Each search of the round adds what it loads, so the
  second of two is caught too. A compaction, a resume, a rewind and `/clear`
  need nothing of their own: a schema that left the messages loads again. An
  agent's set is its own context's, and a fork's starts from the lead's.
- **The schema must be the one the catalog has now.** A server that changed a
  tool since leaves the old one in the context, so that tool loads anew.
  A secret's value masked in the record still matches.
- **A companion counts once a result has named it**, since a native wire
  loads it with that result (*Built-in tools*). Searching for `bashsend`
  after a command went to the background would reference it a second time. A
  wire stepped down sends the companions whole, so there is nothing to load
  there either.
- **No other result counts**: not a schema a refused call was answered with.
- **Keywords count the same tools.** A keyword search ranks and stops at
  `max_results` as ever, then loads what is missing of what it found. The same
  words a second time load nothing, rather than the next tools down.

**Measured** with Haiku 5.5 on both wires it serves, 60 sessions of the
unchanged binary against 60 of this one. A session is three turns: "use the
vercel mcp to check the price of" one domain, then of another, then a third's
availability and price.

| in 60 sessions | Chat Completions, before | after | Messages, before | after |
| --- | --- | --- | --- | --- |
| a later turn searched for a tool it held | 20 | 0 | 8 | 1 |
| a schema was sent a second time | 22 | 0 | 9 | 0 |
| third turns that searched at all | 52 | 12 | 50 | 8 |
| searches | 116 | 74 | 112 | 68 |
| requests | 473 | 432 | 471 | 428 |

What each part did, in 48 sessions an arm:

- The closing line, without the header's sentence, already stopped every
  repeat on Chat Completions.
- The header's sentence has the model load the tools that go together at
  once: third turns that searched fell from 44 to 27 on Chat Completions and
  from 40 to 26 on Messages. The prefix on a server's line did the rest
  (*The listing*).
- Longer headers did no better, nor did a sentence in `toolsearch`'s own
  description, so it has none.
- Asked for the same tool again and nothing more, the model never searched
  for it in a later turn, before the change or after it.

### `toolcall`

```json
{"name": "mcp__github__create_issue", "arguments": {"owner": "…", "repo": "…", "title": "…"}}
```

- **Generic wires only.** It is offered only where a provider can't make a
  tool callable mid-conversation (*Per wire*). There the loaded tool's schema
  arrives as text, and the call goes through this one stable entry.
- **Unwrapped first.** The agent loop unwraps it before anything else sees the
  call (*Permissions, hooks and the record*).
- **Stringified arguments.** Models often send `arguments` as a JSON string
  when it holds nested objects, so a string is parsed first.

### A deferred tool called before it was loaded

The call is routed like any other, by the tool's own name or through
`toolcall`, and an MCP tool's server validates the arguments it gets. One
check runs first, before the `PreToolUse` hook and the permission gate are
asked about the call (*Permissions, hooks and the record*): a call that
leaves out an argument the tool's schema requires was guessed from the name,
so it is answered with the names it left out and the schema, in the
`<functions>` form a search returns (`Catalog::missing_arguments`), and the
next round repairs the call without a search. Arguments that don't parse as
an object count as none given. A complete call goes on to the hooks and the
gate, which see it as they see any call. A deferred built-in tool skips the
check: its executor reads every spelling the tool accepts (`bashwait` takes
`shell_id` for `session_id`, `docs/tools/bash-tools.md`) and words its own
error, so the schema's `required` list would refuse calls that run.

## Per wire

| wire | deferred tools in `tools` | `toolsearch` is | a loaded tool arrives as | it is called |
| --- | --- | --- | --- | --- |
| Anthropic Messages, the Claude models the tool search docs list (4.5 and later) | yes, `"defer_loading": true` | a client tool of ours | `tool_reference` blocks in a tool result; the API expands each in place | directly |
| Responses, `gpt-5.4` and later | no | the native `{"type": "tool_search", "execution": "client"}` | a `tool_search_output` item, for a search; an `additional_tools` item, for a parent's companions | directly |
| Chat Completions, Ollama, Cloud Code, older models on the two above, Meta and xAI on `/responses` | no | a function tool | its JSON schema as text in the tool result | through `toolcall`, or by its own name |

- **Anthropic.**
  - Every tool the session may load is in `tools`, deferred. The API
    requires it: a reference to a tool missing from `tools` is a 400.
  - At least one tool must stay loaded, and `toolsearch` itself never defers.
  - The API takes up to 10,000 deferred tools.
  - The feature is generally available and takes no beta header, so this
    wire keeps `anthropic-version: 2023-06-01` (`providers.toml`); a version
    that refused it would step down (*When a wire refuses*).
  - A search's result is its references alone, the shape the docs show.
    When it loads nothing here, it is its answer in this wire's words
    (*A search's answer, natively*). So a note on a name it missed reaches
    the model here only when nothing loaded.
  - The companions never load here: the API refuses a tool result that
    mixes text with references, which a parent's result would be
    (*Answered*), so they ride every request whole from the first, and a
    parent's result is its text alone.
- **Responses.**
  - Deferred tools are not in `tools`. Our search answers the model's
    `tool_search_call` with a `tool_search_output` holding the loaded
    definitions.
  - That output has no text, so what our answer says beyond its load follows
    the round's last output, as a `developer` message (*A search's answer,
    natively*).
  - A parent's companions arrive in an `additional_tools` item (role
    `developer`), placed after the parent's `function_call_output`. Its tools
    "become available only after that item appears in the input".
  - A replay keeps both items where they were: "preserve the item's
    position".
- **The generic wires.**
  - Deferred tools are not in `tools`.
  - The schema `toolsearch` returns is text the model reads.
  - The call goes through `toolcall`. A call by the real name is routed too,
    for a model that tries it.
- **Choosing the row.**
  - The wire picks its row per model, from a list kept beside the wire.
  - A model that isn't on the list gets the generic row.

**A search's answer, natively.** The executor records the generic answer:
what loaded, the bridge's advice to call it through `toolcall`, its
schemas, then notes: that the load lasts, the tools it didn't load again
(*Loaded once*), the names it couldn't resolve (*Lifecycle*). A
native wire loads the schemas its own way and offers no `toolcall`, so
what it adds to its load is derived from that record
(`tool_search::native_answer`):

- the tools the answer named that the native load leaves out, to be called
  directly. One step down these are the companions, which ride every
  request whole (*When a wire refuses*);
- then its notes;
- all of it when it loaded nothing;
- never its schemas or the `toolcall` advice.

### When a wire refuses

A native row is a guess from the host and the model id
(`tool_search::native_wire`): `api.anthropic.com` for a Claude model the
tool search docs list, `chatgpt.com` or `api.openai.com` for `gpt-5.4` and
later. A gateway in front of either, or a model served differently than its
id says, can refuse what the guess sent. A request answered with a 400 or a
422 whose error names a field its wire's native request sends is sent again
at once, one level down (`tool_search::NativeLevel`). The fields are
`defer_loading` and `tool_reference` on Messages, and `defer_loading`,
`tool_search` and its two items, `additional_tools` and `namespace` on
Responses (`tool_search::is_native_refusal`). Messages also counts its own
name for what a reference expands to, `Tool definitions/code execution
functions`, which is how it refuses a reference mixed with other content in
one result: unrecognized, that refusal failed every later request of the
session, each replaying the result. Three rules keep an unrelated
400 from stepping a session down:

- A field must be a word of its own: `namespace` inside an MCP tool's
  `list_namespaces` doesn't count.
- Only the wire's own fields count: a Messages error about a `namespace` is
  someone else's.
- Of a JSON error, only its message and the parameter it blames are read, so
  a gateway that echoes the request beside a "prompt is too long" isn't
  mistaken for a refusal.

The levels:

| level | a search loads | a parent's companions load |
| --- | --- | --- |
| `Full` | natively | natively, from the parent's result |
| `SearchOnly` | natively | never: they ride every request |
| `Generic` | as text, called through `toolcall` | never |

- A refused request that carried a companion's load steps to `SearchOnly`;
  one that carried none steps straight to `Generic`. The step drops what
  the refusal could have been about, and nothing more.
- The level belongs to the session, one per provider and model
  (`tool_search::NativeLevels`), and only goes down: every later request
  starts where the last refusal left it.
  - Every build of the session's backend binds the same levels
    (`LlmBackend::with_native_levels`), so a rebuild (a setting changed, a
    server connecting, a `/model` switch) never pays a refusal again.
  - Every copy of the client shares them: the lead's, a fork's, a fresh
    agent's.
  - A model not refused yet starts at its wire's first level
    (`NativeWire::first_level`): `Full` on Responses, `SearchOnly` on
    Messages, whose API refuses the result a companion's load would send.
    One switched back to keeps its step (`OpenAiClient::with_model`).
- Below `Full` the companions ride every request whole, and a backend built
  from then on keeps them loaded (`OpenAiClient::loads_companions_natively`):
  - The set built before the refusal still defers them, so the next turn
    rebuilds the backend first (`ReplySource::tool_split_is_stale`, checked
    in `Session::start_turn`). Its listing and `/context` then drop them.
  - A fresh agent launched after the refusal on the same model sends its own
    whole.
  - The rebuild rewrites the prompt cache's prefix once more, on the turn
    after the refusal.
- The retry renders the same messages again, so nothing recorded changes:
  the executor records the generic answer, and each wire derives its own
  form from it as the request is built (*Lifecycle*).
- Any other failure (a 400 about something else, a 5xx, a dropped
  connection) is the provider's, as it always was: no step, no retry.

## When tools defer

**MCP tools defer when their schemas outgrow a budget.**

- **The budget** is the smaller of 10,000 tokens and 5% of the model's
  context window. It is counted by the token estimate
  (`docs/context/token-estimate.md`) over every offered MCP schema.
- **Below it**, one search round would cost more than the schemas, so they
  stay loaded. For comparison, codex defers always and Claude Code past 10%
  of the window.
- **When the check runs.** It runs when the backend assembles its tool set
  (`LlmBackend::assemble_tool_set`), against the window the backend was
  built with: at the first request, and again after each rebuild, which an
  MCP change, a `/model` switch or a setting brings.
  - If the session defers, a server that connects later is deferred as well:
    more schemas only grow the count, so they never touch the cached `tools`.
  - If it doesn't, the server's tools are loaded whole, and the rebuild its
    connection brings checks again.
  - A window learned after the build rebuilds the backend under `auto`:
    MCP servers often connect before the startup probe hears back, so their
    split was made against the 10,000-token cap alone
    (`ToolSearchMode::splits_again`, called from the probe's answer). An
    `ALTER_ZERO_CONTEXT_WINDOW` pin, `on` and `off` never re-split, and a
    window gone unknown keeps the split it had.

**A server can pin its choice** in `mcp.json` (not built yet: the budget
and the row decide for every server):

- `"defer": false` keeps its tools loaded, whatever the budget says. Use it
  for a server the session uses every turn: the tool search guide's advice is
  to keep the most used tools loaded.
- `"defer": true` always defers its tools.
- Absent, the budget decides. It counts only the servers without a pin: a
  pinned-loaded server's schemas are sent whatever it says, and a
  pinned-deferred server's are not sent at all.
- A pin speaks under `auto`. The row's `on` and `off` decide for every
  server, pins included, so one switch can always turn tool search fully on
  or off.
- `az mcp add-json` keeps the key, which its entry parser would otherwise
  drop on the way back to the file; `az mcp add` takes no flag for it.

**The `/settings` row Tool search** has three values:

- `auto` follows the rules above.
- `on` defers every MCP tool.
- `off` defers nothing.

It is seeded from `ALTER_ZERO_TOOL_SEARCH` (`auto`, or a switch's on and off
words) and is unavailable while no MCP server is declared and the model
loads no tool itself (`SettingAvailability::native_tools`, from
`ReplySource::loads_tools_natively`): with neither there is nothing to
defer, the **MCP** row's rule. With **Tools** off it stays available,
as **Skills** and **Image generation** do: nothing is offered, and its value
waits. Changing it rebuilds the backend, so the next request's `tools`
changes once. That is a prefix rewrite the user asked for, like `/model`
(`ToolSearchMode`, `LlmBackend::with_tool_search`).

**The built-in companions** defer whenever the row isn't `off` and the wire
loads them for free (*Built-in tools*). They never count toward the budget:
it decides for the MCP tools alone.

## Built-in tools: the companions defer, the core does not

Of the 2,769 tokens of built-in schemas, 1,096 are the ten companions:

| family | parent | companions | tokens | usable once |
| --- | --- | --- | --- | --- |
| bash (`docs/tools/bash-tools.md`) | `bash` | `bashsend`, `bashwait`, `bashkill`, `bashlist` | 527 | a `bash` result names a session: `Running (session N…)`, or a `wait: 0` start |
| agent (`docs/agents/agent-tools.md`) | `agent` | `agentsend`, `agentoutput`, `agentkill`, `agentlist` | 402 | an `agent` result names an agent's id: every launch, every foreground result |
| tasks (`docs/tools/task-tools.md`) | `taskcreate`, `taskupdate` | `taskget`, `tasklist` | 167 | a task exists: either has answered |

None of them can do anything before its parent has run: there is no session
to type into, no agent to message and no task to read. Many turns never get
that far. So no search is needed: **the parent's result loads its
companions**, by the wire's own mechanism, in the same result that makes them
usable.

- **A family loads together** (`tool_search::FAMILIES`): a result that names
  one companion as a whole word loads every companion of its family not
  loaded yet. A `bash` call that leaves a session running names `bashsend`
  (`Running (session 3, waiting for a password — only bashsend can type
  it)`), so `bashwait`, `bashkill` and `bashlist`, which no result names,
  arrive with it, callable when the model reads the result.
- A `bash` call that exits (`Exit code: N`) names none and loads nothing.
- No task result names `taskget` or `tasklist`, so a `taskcreate` or
  `taskupdate` result loads them whatever it says: a task exists once
  either answers.
- There is no extra model call and nothing for the model to remember.
- A parent called through `toolcall`, which a conversation the bridge
  started replays, is read as the tool it wraps, so its result loads the
  same family.
- The Windows family's wait, kill and list companions follow the same rule.
- **`taskupdate` stays loaded.** The model reaches for it unprompted at every
  step of a plan to keep the checklist true, as it does `taskcreate`.
  Deferred, it would wait on a parent's result again after every
  compaction, and a stale checklist is one the user watches go wrong.

**Where they load.**

- **Responses** can load a tool beside a result: an `additional_tools` item
  after the `function_call_output`. Anthropic can load one only in a result
  of references alone, which a parent's text rules out (*Answered*),
  so on Anthropic the companions ride every request whole, as one step down.

  On Responses the companions defer under `auto` and `on`, whatever the MCP
  tools do, since they cost a request nothing until a turn reaches them
  (`tool_search::defer_companions`, through `split_for_search`, when the
  model the request goes to loads a tool itself,
  `OpenAiClient::loads_companions_natively`). The reminder lists them under
  `builtin`, so after a compaction a `select:` brings one back. A fresh
  agent pinned to a model that loads nothing itself keeps its own.
- **One step down** (*When a wire refuses*) they ride every request whole:
  the client adds them back to `tools` (`OpenAiClient::offered_tools`), and
  the render neither defers nor references them
  (`NativeRender::companions_defer`). A client switched to a model that
  loads nothing itself does the same, so a companion is never out of
  reach.
- **The generic wires** can only load a tool through `toolcall`, and a
  companion is the interactive path: answering a password prompt, waiting on
  a build. That is where a small local model can least afford an indirection,
  and Hermes measured the cost of deferring built-ins on exactly those models
  (below). There the companions stay loaded until an A/B on that wire says
  otherwise.

**`imagegen` defers too** (277 tokens, offered with a ChatGPT sign-in), a
family of one. It is loaded by the result of the built-in `imagegen` skill,
which teaches it and is listed whenever the tool is offered, or by
`select:imagegen`.

**`askuserquestion` defers the same way** (443 tokens, offered wherever
someone can answer, `docs/tools/ask.md`), another family of one, on the wires
where `imagegen` does. Most turns ask nothing. Three things stand in for its
schema:

- **The listing says when to ask.** No parent's result leads to a question,
  and the tool's own description, which says when to ask one, is deferred with
  its schema. Hermes measured what a bare name costs (below), so the listing's
  header adds a sentence, 21 tokens, when it names the tool: `When you are
  blocked on a decision that is the user's to make, load askuserquestion and
  ask.` (`LISTING_ASK`). A run nobody can answer is offered no such tool, so
  it reads no such sentence.
- **A skill that names it loads it**, as the `imagegen` skill's result loads
  `imagegen`, by either spelling: skills written for Claude Code say
  `AskUserQuestion`.
- **`select:askuserquestion` loads it**, by either spelling too, and it stays
  loaded until a compaction (*Loaded once*). The price is one more model round
  before the first question; later ones cost none.

A fork, offered the lead's tools and listing whole, can load it, and its call
is refused as before (`docs/agents/fork-agent.md`). How often a model still
asks unprompted has not been measured here (*Open questions*).

**The core stays loaded**: `bash`, `read`, `write`, `edit`, `agent`,
`taskcreate`, `taskupdate` and `skill`, 1,673 tokens together. The model has
to reach for these unprompted, and a tool it can't see is one it forgets or
pays a search for:

- **Hermes's A/B of deferring its built-ins behind search.**
  - Gains: 7–23% fewer tokens a task.
  - Costs: one or two more turns, and 48% more wall time on a 27B model.
  - Accuracy held: 0.916 deferred against 0.923 loaded, within the runs'
    noise.
  - Its question tool was used in 7 of 18 runs instead of 18 of 18, so
    Hermes keeps `clarify` loaded. The listing's sentence on
    `askuserquestion` is there for this.
- **Claude Code defers its own rarely used built-ins** (the task, notebook,
  web search, cron, plan-mode and worktree tools) and keeps its core loaded.
  It brings the model back to the deferred task tools with a recurring
  reminder.
- **`taskcreate` stays loaded here** rather than being deferred and nudged:
  - its value is being used unprompted;
  - deferred, it would cost a search round, seconds, on every turn that
    plans.

## The prompt cache

The rule of `docs/llm/prompt-caching.md` holds: the tools and the reminder
at the head of every request don't change from one request to the next
unless what they are built from does, and what is new goes at the frontier.

- **The `tools` array holds until the backend is rebuilt.**
  - Whether a tool is deferred or loaded is decided when the backend
    assembles its tool set (*When the check runs*), and every request until
    the next rebuild offers the same `tools`.
  - A rebuild changes them only with what they are built from: an MCP
    change, a `/model` switch, a setting (the **Tool search** row among
    them), a window learned late under `auto`, or a refusal's step down
    (*When a wire refuses*).
- **Loading a tool never adds to `tools`.**
  - On Anthropic, its definition is expanded where its `tool_reference` sits.
    In the docs' words, "The prefix is untouched, so prompt caching is
    preserved".
  - On Responses, it sits in its item, at the end of the context.
  - On the generic wires, it is the text of a tool result.
- **Loaded definitions are part of the conversation.** A replay must send
  them again exactly where they were, which the results' own text makes
  derivable (*Lifecycle*).
- **On Anthropic, deferred tools are left out of the cached prefix** (the
  tool search docs), so a deferred tool that joins `tools` leaves the cached
  `tools` as they were.
- **On Anthropic, no `cache_control` on a deferred tool.** The API refuses one
  with a 400. This wire's breakpoints are on the system block and two
  messages (`anthropic::apply_cache_breakpoints`), never on a tool, and they
  stay so.
- **A server that goes away leaves the catalog at the rebuild its change
  brings.**
  - A result that loaded one of its tools then renders with no reference
    to it: `tool_search::native_loads` keeps only the names the catalog
    holds, so no request references a tool missing from `tools`, which
    Anthropic refuses with a 400.
  - A call to one of its tools reads `unknown MCP tool`, or the nearest
    deferred names (*Permissions, hooks and the record*).
- **MCP definitions keep their stable name order** (`McpManager::tool_specs`),
  with the deferred ones after the loaded set.

## Permissions, hooks and the record

- **A `toolcall` is unwrapped first.**
  - `llm::agent::run_agent` replaces it with the call it names
    (`tool_search::unwrap_tool_call`), before the `PreToolUse` hook
    (`hooks.pre_tool_use`) and the permission gate (`llm::approval`) see it.
  - So a rule, a hook matcher, the prompt, auto mode's classifier and the cell
    all see `mcp__github__create_issue` and its own arguments, never a
    `toolcall` that a rule can't match (Hermes's rule).
- **A call that can't run is answered before anyone is asked about it.**
  Once the calls are unwrapped, the loop answers a wrapper it couldn't
  unwrap and asks the backend's `precheck` about the rest
  (`llm::agent::run_agent`), ahead of the `PreToolUse` hook and the gate. So
  no hook, prompt or auto mode reviewer is asked about a call that won't
  run, and a refusal can't take the place of the answer that repairs it. Its
  cell is red, and its result tells the model why (`error_kind: tool_error`).
  - A wrapper that names no tool, whose `arguments` is not an object, or that
    wraps a tool its round runs its own way (`toolcall`, `toolsearch`,
    `agent`, a task tool) runs nothing.
  - A deferred tool called without an argument its schema requires gets the
    schema (*A deferred tool called before it was loaded*).
  - A call naming a tool that is neither in the request nor deferred, through
    `toolcall` or directly, gets the note a search gives a name it doesn't
    hold: `No deferred tool is named "…". Nearest names: …`
    (`Catalog::unknown_tool`), the lead's and a subagent's alike. A name near
    no deferred one goes on to its executor's `unknown tool` answer, and the
    legacy `bash_session`, which no request offers, still runs
    (`docs/tools/bash-tools.md`).
  - The one cost: a `PreToolUse` hook that rewrites a call's arguments
    (`updatedInput`) can't supply one the schema requires, since the answer
    comes first.
- **A load is not an action.** `toolsearch` and a parent's loads run nothing,
  so they ask nothing. The loaded tool asks when it is called, as it always
  did: `bashsend` as session input, an MCP tool by its server's rules.
- **The record keeps what the provider saw.**
  - The wrapper goes back to the provider in one canonical form,
    `{"name":"…","arguments":…}` holding the inner arguments as the loop
    parsed them, written compactly in the order the model gave its keys
    (`tool_search::wrap_tool_call`). The loop rewrites the round's assistant
    message to it, and the replay rebuilds the same bytes, so the next
    request's prefix is the one the provider cached
    (`docs/llm/prompt-caching.md`).
  - The round's announcement (`StreamEvent::RoundCalls`) carries the
    unwrapped call with `via_toolcall: true`. The batch announcement stamps
    the flag on the cell's record (`ToolCall::via_toolcall`):
    `App::start_tool_batch` in the main view, `AgentRun` in a subagent's,
    whose Ctrl+D derives from its records. `context::record_calls` replays
    a flagged record as the wrapper.
  - A request that no longer offers `toolcall` (tool search turned off, or
    nothing left to defer) sends those calls as the calls they wrap
    (`tool_search::unwrap_held_calls`), so the conversation names only tools
    the model could call. A native request keeps offering `toolcall` while
    the conversation holds a call to it. The offer changes the tools, so the
    cached prefix is lost once either way.
  - A subagent's continuation resumes from its stored messages, which keep
    the wrapper as it was sent.
  - The rollout's `tool` line stores `via_toolcall: true`, and only when
    set, so older rollouts replay as they were sent (`docs/sessions/`).
  - A load needs no field of its own: the result's text says what it loaded
    (*Lifecycle*), and the record is the same on every wire.

## Lifecycle

- **The loaded set is derived, never tracked.** The client reads it off the
  tool results the derived context carries (`context::context_messages`) as
  it builds each request (`tool_search::native_loads`, through
  `NativeRender::derive`): a `toolsearch` result loads the tools its
  `<function>` lines name, and a parent's result the companions its text
  names, once. What the context drops, the model no longer has loaded, so
  the derivation agrees with the provider by construction, and a session
  moved to another wire by `/model` renders the same record that wire's way.
- **Compaction drops the loads** with the tool rounds it summarizes, as codex
  does.
  - The rebuilt prefix carries the whole listing again, and the model loads
    again with `select:` whatever it still needs.
  - That includes a companion, when a shell, agent or task outlived the
    compaction: the listing names the companions under `builtin`.
  - Preloading the family of every live parent was considered and not taken:
    it would be a synthetic round the model never made.
- **What a search needn't load again** is derived the same way, for the
  executor (*Loaded once*).
- **`/resume`** derives from the record, so a resumed session has what it
  had loaded.
- **The Esc-Esc backtrack** truncates history, and the loads go with it.
- **A list change** rebuilds the backend, and the listing with it; the note
  that would carry it without a rebuild is not built yet (*The listing*). A
  call to a tool whose server dropped it reads `unknown MCP tool`, or the
  nearest deferred names (*The prompt cache*).
- **Subagents** get the same split over their allowlist
  (`subagent_tool_specs`).
  - A fresh agent's allowed MCP tools defer against the lead's window when
    its type runs on the lead's model, and against the 10,000-token cap
    alone when its type pins another model, whose window the session never
    learned (`agent_split`).
  - Its briefing names what it left out last, after its servers'
    instructions, as the lead's reminder does; its `toolsearch`
    loads from its own catalog, and needs no `tools:` grant of its own: the
    catalog holds only what the allowlist let in.
  - The agent view's `/context` counts the same split
    (`ReplySource::agent_tool_definitions`).
  - A fresh agent with `bash` defers `bash`'s companions the same way.
  - A fork keeps the lead's `tools` byte for byte, which is what lets it share
    the lead's cache (`docs/agents/fork-agent.md`). It inherits the lead's
    loads with its history.
- **The `/compact` request** is already sent without tools
  (`docs/context/compact.md`), so there is nothing to defer.

## On screen

- **A `toolsearch` cell** is built from the `skill` cell, its sibling:
  `● ToolSearch(github pull request)` over `⎿  Loaded 2 tools`. The row counts
  the tools and never names them: a `select:` query above it already does,
  and a server's names are long. The names and schemas reach only the model
  and Ctrl+D. A search that loads nothing new reads `2 tools already loaded`,
  one that loads part of what it found `Loaded 1 tool · 1 already loaded`,
  and one that finds nothing `No matching tools`. The cell stands on its own in
  every view, as the `skill` cell does; folding it into its group's line as
  `loaded 2 tools`, without **Verbose output**, is not built yet
  (`docs/tools/tool-groups.md`).
- **A parent's loads are silent.** They are part of the result that the
  parent's cell already shows.
- **A `toolcall` cell** is the unwrapped tool's own cell
  (`● Github - create_issue (MCP)(title: "…")`). Nothing on screen says the
  call came wrapped.
- **`/context`** (`docs/context/context-usage.md`):
  - the listing and the loaded schemas count in the **MCP tools** row, which
    counts the loaded and the deferred tools alike; one part per server
    says how many of its tools it holds, `deferred` after the count where
    the listing only names them (`github · 98 tools deferred`);
  - the listing's `builtin` line counts under **System tools**, as one
    `builtin · 10 tools deferred` part, and so does the whole section when
    it lists no server;
  - `toolsearch` and `toolcall` count under **System tools**.
- **`/mcp`'s server page (not built yet)** says whether its tools are
  deferred and why, for example
  `deferred: 18.5k tokens of schemas is over 5% of the window`.

## Where it plugs in

| what | where |
| --- | --- |
| the catalog of deferred specs, BM25 ranking, `select:` and `+word`, the listing and its budget, the two specs, the unwrap | `src/llm/tool_search.rs` |
| the split into loaded and deferred | `tool_search::defer_mcp`, through `split_for_search`, which `LlmBackend::assemble_tool_set` calls for the lead and `subagent_tool_specs` for a fresh agent's launch, briefing and `/context` count (`src/llm/backend.rs`) |
| routing a `toolsearch` call | `tool_search::run_tool_search`, beside `is_skill_tool` and `is_mcp_tool` in the lead's and the subagent's execute closures, a fresh agent's over its own catalog and a fork's over `SubagentConfig::lead_deferred` (`src/llm/backend.rs`) |
| loading a tool once | `tool_search::LoadedTools`, read off a round's messages in the lead's and a subagent's round closures when its reply searches (`src/llm/backend.rs`), and handed to `run_tool_search` |
| unwrapping `toolcall` | `llm::agent::run_agent`, before `hooks.pre_tool_use` |
| answering a call that can't run | the `precheck` the lead's and the subagent's `run_agent` calls pass (`Catalog::missing_arguments`, then `Catalog::unknown_tool`), asked by `llm::agent::run_agent` after the unwrap and before `hooks.pre_tool_use` (`src/llm/backend.rs`) |
| a call's `via_toolcall` | `RoundCall` (`src/stream/event.rs`), stamped on `ToolCall` by `App::start_tool_batch` and `AgentRun`, replayed by `context::record_calls`, kept by `session::ToolRecord` |
| a result's loads | derived as each request is built: `tool_search::native_loads` over its messages, through `NativeRender::derive` in `OpenAiClient::stream_chat` (`src/llm/openai.rs`) |
| the native wire and its level | `tool_search::native_wire`, `tool_search::NativeLevel` and `tool_search::is_native_refusal`, held by `OpenAiClient`; the session's `tool_search::NativeLevels`, which `ModelSession` hands every build through `LlmBackend::with_native_levels`; each client gets its catalog through `OpenAiClient::with_deferred`, the lead's, a fork's and a fresh agent's alike |
| a parent naming its companions | the bash and agent executors' results, and a skill's that names `imagegen` or the ask tool, read by `tool_search::native_loads` through `tool_search::FAMILIES`; a task tool's result loads its family unread |
| deferring the companions | `tool_search::defer_companions`, through `split_for_search`, where `OpenAiClient::loads_companions_natively` says the model loads a tool itself; `OpenAiClient::offered_tools` sends them whole one step down |
| the wires | `anthropic::build_native_payload`: `defer_loading` on the deferred tools and `tool_reference` blocks in a loading result; `responses::build_native_payload`: the `tool_search` declaration and the `tool_search_call`, `tool_search_output` and `additional_tools` items; the chat wires take only the two specs |
| `/context`'s count | `context_usage::breakdown`, which cuts the section at `tool_search::LISTING_HEADER`, found from the end, only where `tool_search::listed_groups` reads it back whole |
| the listing section | `LlmBackend::deferred_tool_listing` (a `ReplySource` method), composed into the reminder by `Session::sync_listings` (`src/tui/models.rs`), after `mcp::instructions_section` |
| the row | `SettingKey::ToolSearch` and `SessionSettings::tool_search` (`src/settings.rs`), seeded by `tui::config::apply_setting_overrides`, applied by `ModelSession::set_tool_search` and read by `tool_search::defer_mcp` |
| `defer` | `src/mcp/config.rs` (not built yet) |

## Testing

- **Unit tests, pure:**
  - BM25 ranking and `select:` resolution over a fixed catalog;
  - each rung of the listing's budget, and a listed name after its line's
    prefix selecting its tool;
  - a tool the context holds named and not loaded again, by `select:` and by
    keywords, in the same round and in a later turn, for the lead and a
    fresh agent, until a compaction drops it or its server changes it
    (`llm::backend`'s tests too);
  - the split for each wire and each setting;
  - the unwrap's repair of stringified arguments, and the wrappers it
    refuses;
  - a `toolcall` hooked, gated and run as the call it wraps, and the
    wrapper it goes back in (`llm::agent`'s tests);
  - a call `precheck` answers neither hooked, gated nor run, the one beside
    it run as ever (`llm::agent`'s tests), and a guessed and a misspelt call
    answered under a gate that refuses every call it would ask about, which
    never sees them, for the lead and a fresh agent (`llm::backend`'s tests);
  - the flag stamped by the batch announcement, in the main view and a
    subagent's, replayed wrapped, and on the rollout's line only when set;
  - the loads derived from a request's messages alone: what a search's
    answer named, the companions a wrapped call's result names, and nothing
    for a wrapped call the loop refused or a tool no longer deferred;
  - a family loaded whole by the result that names one of it, and the
    task family by any task result;
  - one step down, a companion neither deferred, referenced nor called in
    the loaded namespace, and offered whole by the client;
  - the lead's and a fresh agent's companions deferred only where their
    own model loads a tool itself, and listed under `builtin`;
  - the ask tool deferred with them only where it is offered, the listing's
    sentence on it there and read back by `/context`, its load by a skill
    that names it either way, and a native turn that searches for it, asks
    and gets the answer;
  - `/context`'s `builtin` line under **System tools**, and the row
    available on a native wire with no server;
  - the listing read back only whole, so `/context` cuts it from the
    servers' instructions it follows and leaves a server's quote of its
    header to them.
- **A headless run** (`tests/headless.rs`): a server past the window's
  budget rides as `toolsearch`, `toolcall` and its tools' names, which
  close the reminder right after the server's instructions, and
  `ALTER_ZERO_TOOL_SEARCH` sends every schema (`off`) or none (`on`). A
  deferred tool is searched for and run through `toolcall` on a scripted
  server, by the lead and by a fresh subagent from its own catalog.
- **The row** (`smoke.sh` Phase 190): cycled against a stub provider, it
  changes the next request's `tools` and the reminder's listing at once.
- **A window learned late** (`smoke.sh` Phase 191): a stub provider holds
  its model list back until a server has connected and a request has gone
  out with its tools, then names a window whose 5% they outgrow; the next
  request offers `toolsearch` in their place and lists them by name.
- **Native loading** (`llm::openai`'s and `llm::backend`'s tests, a
  loopback stand-in taken for a native host): each native wire declares,
  references and replays what a search loaded; a refusal steps one level
  down and the next request starts there; the lead, a fork and a fresh agent
  each send their own deferred tools to load and offer no `toolcall`.
- **Wire tests, not built yet** (`tests/wire_history.rs`, the loopback
  stand-in), on each wire:
  - a deferred MCP tool is searched, loaded and called;
  - a `bash` call leaves a session and `bashsend` is then called;
  - the next turn's request carries each load where the provider saw it,
    with the prefix byte-identical.
- **The offline demo**: the `tool-search` scenario searches six
  deferred tools through the real `run_tool_search` and loads two
  (`docs/testing/dummy-backend.md`), and `smoke.sh` Phase 189 checks that
  the cell counts what loaded while the schemas reach only Ctrl+D. It
  calls neither: the demo has no server to answer.
- **Live tests, `#[ignore]`d, not built yet:** one per open question below,
  each a request against the real API.
- **An A/B in Hermes's shape, not run yet,** before the companions defer on
  a generic wire.

## Answered

- **Anthropic: may one tool result mix text and `tool_reference` blocks?**
  No. Asked of the live API in December 2026 (`claude-haiku-5-5`): a
  result holding a text block and a reference is a 400, "Tool
  definitions/code execution functions cannot be mixed with other content".
  References alone are accepted, and so is text alone, or a text block
  beside the result in the same message. A parent's result needs both, and
  sending it failed the request and every later one, each replaying it. So,
  as planned for this answer, the companions stay loaded on Anthropic
  (`NativeWire::first_level`), a `toolsearch` result carries references
  alone, the cell keeping its summary, and the refusal's wording steps a
  session down (*When a wire refuses*).

## Open questions

1. **Responses: which models and endpoints take `tool_search` and
   `additional_tools`?**
   - The question covers the ChatGPT sign-in's endpoint, where codex sends
     `tool_search`.
   - It also covers the stateless replay this wire uses (`store: false`,
     every item sent again).
2. **The generic wires: do small models use `toolcall` reliably?** The A/B
   compares a small local model calling the companions through `toolcall`
   with calling them directly, by Hermes's measures: turns, wall time and
   success.
3. **What does each provider do with a call to a deferred tool that was never
   loaded?**
4. **Responses: is a loaded tool called in the `functions` namespace?**
   - codex declares what a search loaded inside a `functions` namespace and
     reads the call's `namespace` back, as this wire does
     (`tool_search::LOADED_NAMESPACE`).
   - OpenAI's client-search example returns plain functions.
   - A refusal that names `namespace` steps the wire down (*When a wire
     refuses*), so a wrong guess costs one retry, not the session.
5. **Does the listing's sentence keep the model asking?** The A/B compares
   how often a model raises a question it should, with `askuserquestion`
   deferred and with it loaded (**Tool search** `off`), on the Responses wire.

## Sources

- [Anthropic: tool search tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool)
  - `defer_loading`;
  - `tool_reference` results from a client tool;
  - caching;
  - limits: 10,000 deferred tools, at least one loaded tool, the search tool
    never deferred.
- [OpenAI: tool search](https://developers.openai.com/api/docs/guides/tools-tool-search)
  - the client-run `tool_search` and `tool_search_output`;
  - `additional_tools`;
  - namespaces;
  - `gpt-5.4` and later.
- `openai/codex`: `tool_search` over deferred MCP tools, ranked by BM25.
- `nousresearch/hermes-agent`:
  - `tool_search`, `tool_describe` and `tool_call`;
  - the listing budget;
  - the A/B of deferring built-ins.
- `anomalyco/opencode`: Code Mode's field-weighted BM25.
