# Tool search — deferred tool schemas, loaded on demand

Every request carries the schema of every tool it offers, and an agentic turn
sends a request per round. Most of those schemas are for tools a given
conversation never calls: the four agent companions until an agent is
launched, the four session companions until a command is left running,
`imagegen` until someone wants a picture, and above all the MCP servers'
tools — one connected server
can bring dozens of them, and a GitHub server alone is tens of thousands of
tokens. **Tool search** holds those schemas back. The request carries their
**names** instead, plus one small tool, `toolsearch`, that loads the ones the
model needs; a loaded tool is callable from the next round on, natively, by
its own name.

What the built-in schemas cost, measured with the app's own estimate
(`tokens::estimate` over each spec as serialized, the `/context` page's
rule):

| tools | ≈ tokens | deferred |
| --- | ---: | --- |
| `bash` `read` `write` `edit` | 847 | no — every turn uses them |
| `agent` | 308 | no — the entry point to delegation |
| `skill` | 121 | no — the skills listing names it |
| `askuserquestion` | 485 | no — see *What stays loaded* |
| `bashsend` `bashwait` `bashkill` `bashlist` | 528 | yes, loaded by themselves once a session exists |
| `agentsend` `agentoutput` `agentkill` `agentlist` | 436 | yes, loaded by themselves once an agent is launched |
| `taskcreate` `taskget` `tasklist` `taskupdate` | 676 | no — see *What stays loaded* |
| `imagegen` | 301 | yes, loaded by itself with its skill |
| every MCP tool | anything | yes |

So the built-ins that can wait come to ≈1.3k tokens — ≈1k where `imagegen`
is not offered, which is any session without the ChatGPT sign-in — against
≈300 for `toolsearch` itself and the listing: too little to be worth a
prompt-cache miss per load, which is why the default, `auto`, leaves a set
this small inline (*When anything waits*). An MCP server is another matter:
one sends none of its schemas until the model asks for one.

## What the three reference harnesses do

All three were read at source (`/tmp` clones, read-only) before this was
designed; the table is what each does, and the design below takes a piece
from each.

| | Claude Code | Codex | Hermes |
| --- | --- | --- | --- |
| deferred | every MCP tool; many built-ins (`AskUserQuestion`, `Task*`, `SendMessage`, `TaskOutput`/`TaskStop`, `WebFetch`, …) | every MCP tool, the V1 multi-agent tools | every MCP and non-core tool, plus a default list (todo, process manager, image generation, …) |
| always loaded | `Bash`, `Read`, `Edit`, `Write`, `Glob`, `Grep`, `Agent`, `Skill` | the core tools | the core tools — `clarify` (ask the user) on purpose |
| on by default | yes, no threshold (`auto:N%` opt-in) | yes, every bundled model | yes, whenever anything is deferrable |
| the model learns names from | a name-only listing — once prepended, now deltas appended at the end of the conversation | a namespace listing in developer messages, diffs appended | a budgeted `- name: first sentence` catalog in the search tool's own description |
| a loaded tool becomes callable by | the Anthropic API: `tool_reference` blocks in the result, the tool sent with `defer_loading: true` | the Responses API: a client-executed `tool_search_output` item carrying the schemas | a bridge: `tool_describe` returns the schema, a generic `tool_call` invokes it |
| what is loaded is | re-derived from the history every request (and carried on the compaction marker) | the history itself (the server reads it) | the history itself |
| a call to a tool never loaded | is dispatched; a hint is appended if its arguments fail to validate | is dispatched | is routed through the bridge and validated |
| search | weighted term scoring, `select:`, `+required`, an `mcp__` prefix form | BM25 over names, descriptions and parameter names | BM25 with stemming, a rarest-term gate and a coverage floor |
| other providers | none — every tool inline | none — deferred tools need a supporting model | the bridge is universal |

The lessons that shaped this:

- **Keep the ask-the-user tool loaded.** Hermes measured deferring it: its
  use collapsed from 18/18 to 7/18 ("the ask-the-user affordance must be
  ambient, a stub is not enough").
- **The listing matters.** Without one a model substitutes a visible tool or
  declares a capability missing (Hermes); names alone are enough to select
  by (Claude Code's own A/B on extra search hints found no benefit).
- **A loaded tool must not move the cached prefix**, where the wire allows
  it. Tool schemas render *ahead of* the conversation on every provider, so
  a change to `tools[]` re-reads the whole prompt once. Claude Code and Codex
  both lean on a provider-side mechanism for exactly this reason, and Hermes
  never changes the array at all — which is why all three can defer by
  default. A client-side load cannot say the same, so here the default
  defers only what is big enough to be worth a miss.
- **Search must admit few, precise matches.** Here a match is *loaded*, so a
  loose search grows every later request. Hermes's two gates — the query's
  rarest term must match, and a long query must match half its terms — were
  added after real failures ("send gmail email" returning tools that only
  shared `email`).
- **Re-derive, never store.** What a conversation has loaded is a function of
  its messages, so a resume, a rewind, a compaction and a subagent all agree
  with no state to carry.

## The design

### What is deferred

`llm::tool_search::is_deferrable` is the whole policy:

- **Every MCP tool** (`mcp__server__tool`).
- **Three built-in families**, each loading whole — a member loaded loads its
  siblings, since they only make sense together and one load is one change
  to the request:

  | family | members | loads by itself when |
  | --- | --- | --- |
  | sessions | `bashsend` `bashwait` `bashkill` `bashlist` | a `bash` result leaves a session alive — the `Running (session …)` frame, a background launch, a Ctrl+B handoff — or a waiting-session notice arrives |
  | agents | `agentsend` `agentoutput` `agentkill` `agentlist` | the conversation calls `agent` |
  | images | `imagegen` | the conversation loads the `imagegen` skill |

  The loads-by-itself column is what keeps the deferral free where a result
  names a companion: a `bash` call that stops at a prompt says *answer it
  with bashsend*, and by the round the model reads that, `bashsend` is in its
  tool list.

#### What stays loaded

`bash`, `read`, `write`, `edit` (every turn), `agent` (delegation's entry
point — the subagent types ride the reminder), `skill` (the skills listing
names it), `askuserquestion` (Hermes's measurement above) and the four task
tools: the live checklist under the status line is the session's planning
surface (`docs/tools/task-tools.md`), a model that is not shown the tools does not
think to plan, and Claude Code, which defers its own, makes up for it with
recurring reminders to use them — not worth ≈680 tokens. `toolsearch` itself,
whenever anything is deferred.

### When anything waits

The `/settings` **Tool search** row (per directory, like the others,
`docs/config/per-directory-state.md`) has three values, and `ALTER_ZERO_TOOL_SEARCH`
seeds it for a run (`auto`, `on`/`true`/`1`/`yes`, `off`/`false`/`0`/`no`):

- **`auto`** (the default) defers only once the deferrable schemas together
  reach **a tenth of the model's context window or 10,000 tokens, whichever
  is smaller** (`tool_search::auto_threshold`, `defers`) — Claude Code's
  `auto` line, capped, since a schema costs what it costs on every request
  however much room the window has left. The window is the session's (the
  config's `context`, which `ALTER_ZERO_CONTEXT_WINDOW` overrides); an unknown
  one counts as 128k. The built-ins alone are ≈1.3k, so they cross it only on
  a window under ≈13k tokens: below the line every request is exactly what
  `off` sends. One server of a few dozen tools crosses it.
- **`on`** defers whatever can be deferred, whatever its size.
- **`off`** is exactly the behaviour before this existed: every tool
  inline, no `toolsearch`, no listing.

The choice is made where a tool set is built — `sync_tool_specs` for the
lead, `subagent_tools` for each subagent type over what its own allowlist
admits, against the session's window or, for a type pinned to another
model, the unknown one — so a server connecting mid-session can take a
session over the line, and the derivation below keeps every tool the
conversation already called declared across the switch. A value saved while
the row was a switch reads as `on`/`off`, and one this build does not know
as `auto`, rather than failing the settings file. The library default is
**off** — `LlmBackend::configure` sends everything, so an embedder or a test
sees the same tool set as before; the boundary sets the mode
(`with_tool_search`).

### What the model is told

**The listing** — a section of the `<system-reminder>` the derived context
leads with (`crate::reminder`), last, after the MCP servers' instructions:
both change when a server connects, and only what follows a changed section
re-renders into the prompt cache.

```text
The following deferred tools are available through toolsearch. Their schemas are not loaded: load the ones you need with toolsearch (query "select:<name>[,<name>...]") before you call them.

- bashsend, bashwait, bashkill, bashlist: answer, wait on, stop or list a command bash left running
- agentsend, agentoutput, agentkill, agentlist: message, check on, stop or list the agents you launched
- imagegen: make or edit an image
- mcp__github__create_issue: Create a new issue in a GitHub repository.
```

A built-in family is one row. An MCP tool is a row of its own, its
description's first sentence cut at 80 characters. The section is budgeted —
1% of the model's window in characters, the skills listing's rule — and
degrades rather than dropping a tool: full rows, then MCP names alone, then
one row per server (`- mcp__github__*: 93 tools — find them with toolsearch
keywords`). The built-in rows never degrade; there are four.

The section is not stored: like every other section it is rendered at the
boundary into `App::listings` (`Session::sync_listings`, from
`ReplySource::deferred_tools_listing`) and composed into the reminder per
turn, so Ctrl+D shows it and the `/context` page counts it (its own
**Deferred tools** category).

**The tool** — short, since it rides every request:

```json
{"name": "toolsearch",
 "description": "Load deferred tools — the ones listed by name in the system-reminder — into your tool list so you can call them. They stay loaded for the rest of the conversation; load all you need in one call.",
 "parameters": {"type": "object", "properties": {
   "query": {"type": "string", "description": "\"select:<name>[,<name>...]\" loads tools by name; keywords find tools by what they do (a +word must match)."},
   "max_results": {"type": "integer", "description": "How many keyword matches to load (default 5)."}},
  "required": ["query"], "additionalProperties": false}}
```

The name is one lowercase word, the repo's convention (`askuserquestion`,
`taskcreate`), and is **not** `tool_search`: the Responses API and xAI
reserve that one (Hermes renames its bridge on those wires for the same
reason).

### The query

- **`select:a,b,c`** — those tools, in that order. Each name is matched
  case-insensitively against the wire names, then as a display name
  (`AgentSend`), then — for an MCP tool — as a unique tool part
  (`create_issue` → `mcp__github__create_issue`). A name that is already
  loaded is reported loaded (Claude Code: "a harmless no-op that lets the
  model proceed without retry churn"); one that is no deferred tool is named
  in the answer.
- **A bare tool name** is a select of one (Claude Code saw models drop the
  `select:` prefix after a compaction).
- **`mcp__server__…`** — a prefix: the server's tools whose names start with
  it, case-insensitively (a wire name keeps its server's and tool's capitals,
  so `mcp__github__` finds `mcp__GitHub__createIssue`), up to `max_results`.
- **Keywords** — ranked. Each tool is a document of its name's parts
  (`mcp__`, `__`, `_`, `-` and camelCase split; the server part kept apart),
  its description, its top-level parameter names and, for a built-in family,
  a few curated keywords (`subagent progress output` for the agent
  companions — Codex's `spawn_agent` carries the same kind of list). Terms are lowercased and
  lightly stemmed (`creating`/`created`/`creates` → `creat`). Scoring is
  BM25 (k1 1.2, b 0.75) with the name weighted ×3 and the server and keywords
  ×2. Then the gates, before anything is loaded:
  - a `+word` must match;
  - the query's **rarest** term (fewest tools contain it, among the terms
    that match any) must match;
  - a query of four or more matching terms must match at least half of them.

  The best `max_results` (default 5, at most 20) are loaded — each pulling in
  its family.

### The answer

The model reads a short text — never the schemas, which ride the request
itself from the next round on:

```text
Loaded: agentsend, agentoutput, agentkill, agentlist
They are in your tool list now — call them directly.
```

with an `Already in your tool list:` line for a name that was never
deferred, a `No deferred tool named:` line for one that does not exist, and,
when nothing matched:

```text
No deferred tool matched "send slack". The deferred tools are listed in the system-reminder: select one by name, or try other keywords. Some MCP servers are still connecting (slack); their tools can be loaded once they connect.
```

(the last sentence only while a server is connecting — Claude Code's
wording, so a search racing a slow server is told to wait rather than that
the tool does not exist). A select of tools every request already carries
loads nothing and fails nothing (`Nothing to load: bash is already in the
tool list`), and a session that defers nothing at all — tool search off, a
model calling the tool anyway — is told `Nothing is deferred in this session:
every tool is already in your tool list.` rather than pointed at a listing
that does not exist.

The **cell** says it in a line, through the two-text split every
`ToolOutcome::context` call uses (`docs/tools/ask.md`): `● ToolSearch(select:…)`
over `⎿ Loaded 4 tools: agentsend, agentoutput, agentkill, agentlist` — red
`⎿ No deferred tool matched` when nothing was loaded. Claude Code hides its
call outright; here it is shown, quietly, because a loaded tool changes what
every later request carries and the user can see why.

### What is loaded — derived, never stored

`DeferredTools::loaded(messages)` reads the conversation the round sends and
returns the deferred tools it has loaded:

1. each `toolsearch` result's `Loaded:` line (paired to its call by id);
2. every deferred tool the conversation **calls** — so a tool the history
   names is always declared to the provider, whatever route it took there;
3. the loads-by-themselves of the table above;
4. each of those pulling in its family,

all intersected with the catalog the backend holds now: a tool whose server
disconnected is simply not loaded any more.

It runs at **every round top**, so the tools a round offers are a pure
function of the messages it sends. Everything follows from that:

- **Resume, rewind, `/clear`** — the history is the state.
- **Compaction** drops what the summary replaced, so a tool loaded long ago
  and not called since unloads with it (Codex's behaviour; it keeps later
  requests small), while a tool called in the kept tail stays (rule 2). A
  model that remembers one from the summary loads it again, or calls it.
- **A subagent** derives from its own messages, on its own catalog.

### What each round sends

`tools` = the loaded-always specs, then `toolsearch`, then the loaded
deferred specs in **catalog order** (built-ins in definition order, MCP tools
by wire name — `McpManager::tool_specs`' order), so a given set always
serializes the same bytes whichever order it was loaded in.

**On every wire but Anthropic's**, that is the whole story: a load changes
`tools[]`, so the round after it reads the prompt uncached once — the cost
the providers' own mechanisms exist to avoid, paid once per load event,
against every request of the conversation sending fewer schemas. The
families keep the events few (one load brings a whole family), and the
loads-by-themselves cost no extra round trip.

**On the Anthropic wire** the request takes the API's own shape, Claude
Code's: the specs a search loaded ride with `"defer_loading": true`, and a
`toolsearch` result is translated into `tool_reference` blocks
(`anthropic::blocks_of`), so the API renders each schema at the result's
place in the history instead of in the tools block — a search never moves
the cached prefix (`docs/providers/claude.md` *Tool search*). The rest of the crate never learns it
exists — the result is the same `Loaded:` text everywhere; only the
translation reads it:

- **Only where it is taken** (`anthropic::supports_tool_references`): the
  Messages wire on `api.anthropic.com` itself — a proxy in front of it may not
  know the shape — and a model that takes references. The API's tool search
  page lists every model from Claude Opus 4.5, Sonnet 4.5 and Haiku 4.5 on and
  none before, so Opus 4 and 4.1, Sonnet 4 and every Claude 3 get the plain
  shape, while a model the rule has not heard of, newer than all of them,
  gets the native one. (Claude Code's gate, as read, refuses every Haiku; the
  page lists Haiku 4.5 and 5.5.) A subagent whose type pins another model
  asks again for its own.
- **Only once something is loaded.** Before that the request is exactly what
  it was, and no header changes even then: the shape is stable on the API and
  the page asks for no `anthropic-beta`. (Claude Code, as read, still names
  `advanced-tool-use-2025-11-20`; this sends only what the page asks for.)
- **Only what a search loaded first is deferred.** The API shows a
  `defer_loading` tool only where a reference names it, and only a search's
  result carries references, so a tool loaded any other way — a family
  loading by itself, a call before any search — rides the tools block as on
  every other wire, moving the prefix once; marked, its schema would be shown
  nowhere. Each tool keeps the route that loaded it first
  (`DeferredTools::loaded_by`): a later search naming a tool already in the
  tools block leaves it there, and a later call of a searched tool leaves it
  deferred, so neither moves the prefix again.
- **A reference never names what the request lacks** — the API answers that
  with a 400 — so only the loaded names the round actually sends with
  `defer_loading` become references; a result naming none stays text.
- **The search's own words ride after the batch.** Text beside a reference
  inside one `tool_result` is a server error, and a tool result may not
  follow text in its message, so the result's `Loaded:` text becomes a text
  block after the round's last tool result. It also keeps the prompt from
  ending on the rendered `</functions>`, which Claude Code found makes a
  model stop (≈10% of the time, in its A/B).
- **A refusal is routed around.** A 400 that names `defer_loading` or a tool
  reference — the API's own two refusals of the shape are `At least one tool
  must have defer_loading=false` and `Tool reference '…' not found in
  available tools` — latches the native shape off for the backend — every
  clone, its subagents' too — and the same round is asked again in the plain
  one (`backend::stream_searching_round`): the shape follows the API's tool
  search page and Claude Code's production code but could not be tried
  against the live API here, and an unexpected refusal must cost nothing.

**The compaction measure counts the loaded schemas** on every wire, since
the API bills a schema rendered at a reference like one in the tools block:
before a round goes out it adds what that round's loaded tools carry beyond
the request the provider last counted (`backend::loaded_schemas`,
`docs/context/background-compaction.md` *The lines on the gauge*), so a
search that loads a large server near the ceiling compacts first instead of
overflowing the window.

### A call to a tool that was never loaded

It runs. All three references dispatch it (only Claude Code even checks), and
refusing would cost the same round trip a search does. What changes is the
answer when it **fails** — most likely its arguments, written without the
schema: the model-facing text gains

```text
agentsend was called before its schema was loaded, so its parameters were guessed. It is in your tool list now — check them there and call it again.
```

and rule 2 above loads it (with its family) from the next round. The
permission gate, the hooks and the classifier see it as any other call.

### Subagents

A subagent's tools are its type's allowlist over the session's set
(`docs/agents/subagents.md`), split the same way: its catalog is the deferrable
tools its type may call, its briefing carries their listing, and its rounds
— and its session view's `/context` page (below) — derive what is loaded
from its own messages. A type whose `tools:` names its
tools explicitly and leaves out `ToolSearch` gets them all inline (Claude
Code's rule): the author listed what the agent needs, so nothing should wait
behind a search the agent was never given.

### `/context`

The page counts what the next request carries: the always-loaded tools plus
the ones the conversation has loaded (`App::set_deferred_tool_definitions`,
`App::loaded_deferred_tools` over the same derived messages — the footer
gauge's whole estimate counts them the same way), and the
listing as its own **Deferred tools** category, counted in tools rather than
rows, whose detail opens on what is held back —
`8 tool schemas (≈964 tokens) stay out of every request until the model loads
them.` (`context_usage::Breakdown::held_back`) — over its rows.

Inside a subagent's session view it counts that agent's split the same way:
its type's tools plus the ones its own transcript has loaded, and the rest of
its catalog held back (`ReplySource::agent_deferred_tool_definitions`, built
and kept by the backend with the type's sent set).

## Tests

- `llm::tool_search` — the policy, the split, every query form, the gates
  (each proven by a test that fails without it), the answer's two texts, the
  derivation's every rule, the catalog-order specs and the listing's tiers.
- `llm::backend` — the split through every attachment in any order, the
  subagent rule and the held-back half its view's page counts, the
  briefing, the round's widened client and its native
  marks, the refusal latch, and a turn over a loopback stub whose second
  request carries the tool the first round loaded.
- `app::tests::context_usage` — `/context` and the footer gauge's whole
  count the schemas the conversation loaded, and inside an agent's session
  view the ones its own transcript loaded, with the rest held back.
- `llm::anthropic` / `llm::openai` — the native shape, its gates, and a
  request deferring a tool sending no header it did not send before.
- `llm::tool_search` / `settings` — the three values, their grammar and
  saved spelling (a flag read as the mode it meant), `auto`'s line, and the
  task tools riding every request.
- `tests/headless.rs` — the real binary: under `auto` `imagegen` rides the
  first request inline, and under `on` it is named in the first request's
  listing and in the tools of the next once the model called it.
- `smoke.sh` Phase 179 — under `on` the cell, both requests' tools, the
  `/context` row; under `off` and `auto` every tool inline on the stub's 200k
  window — against a recording stub. Every other phase runs with
  `ALTER_ZERO_TOOL_SEARCH=0` exported, so the screens they assert on — an MCP
  server's tools on `/context`, a companion a stub model calls — are the ones
  they were written against.

## Limits and what was left

- **A load re-reads the prompt once on every wire but Anthropic's.** The
  Responses API's client-executed `tool_search` (Codex's route) would keep
  the prefix there too; it needs a new item type in both directions and
  namespaced function calls, and is the next step.
- **On Anthropic's, a load without a search re-reads it once too.** A family
  loading by itself, or a call before any search, has no search result to
  reference it, so it joins the tools block. The API's mid-conversation
  `tool_addition` would surface it by reference instead, but it is a beta
  that only some of the models taking references accept.
- **The listing is re-rendered at the head.** A server that connects after
  the first turn changes the reminder, so that turn reads the conversation
  uncached once — as an MCP server's instructions already do, and cheaper
  than before, when the same connect changed `tools[]`. Claude Code and Codex
  append deltas at the end instead; that would need announcements recorded
  in the history.
- **An MCP tool cannot opt out yet.** Claude Code reads
  `_meta["anthropic/alwaysLoad"]`; Codex has a per-server setting.
