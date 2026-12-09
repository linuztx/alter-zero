# Tool search: deferred tools

Every request carries the full JSON schema of every tool it offers, and
almost none of them are called. GitHub's own MCP server with all its
toolsets on is 96 tools; measured with this app's estimator
(`tokens::estimate`) over the schemas exactly as `McpManager::tool_specs`
sends them, that is **26,082 tokens**, before the built-ins' 3,416 —
**29,498 tokens of schemas** on every request, 90 % of a 32k local model's
window and 15 % of a 200k one, paid again on every request the prompt cache
cannot serve: the session's first, the first after a compaction, after the
cache expires, and every request to a host with no cache at all.

Tool search sends a tool's **name** instead, and its schema only once the
model asks for it. The same session's tool definitions drop to **4,119
tokens (−86 %)**: the eager tools, a `toolsearch` tool (117), a `toolcall`
tool (77) and a catalog of names (513). Loading two tools for the first time
costs ~840 tokens once, and one extra model round trip. On the two wires
that load a tool themselves, the Messages API and the ChatGPT backend, the
model then calls it by its own name, `toolcall` is not sent at all and the
follow-up built-ins are deferred too: **about 2,900 tokens (−90 %)**
(*Native loading*).

Code: `src/llm/tool_search.rs` (the pure core: the plan, the query, the
ranking, the catalog, the specs, the unwrap, what a native request loads),
`src/llm/backend.rs` (the tool set and the two routes), `src/llm/agent.rs`
(the unwrap seam), `src/app/tools.rs` and `src/context.rs` (the record and
its replay), `src/llm/anthropic.rs` and `src/llm/responses.rs` (the native
renderings), `src/llm/openai.rs` (the step down), `src/settings.rs` (the
row), and at the boundary `src/tui/models.rs` (the build and the catalog)
and `src/tui/config.rs` (the variable).

## Where the design comes from

Four harnesses do this; none does all of it.

| | catalog | loading | how a loaded tool is called | weakness |
| --- | --- | --- | --- | --- |
| codex | none: a one-line hint per namespace | Responses' native `tool_search`, BM25, 8 results | natively — the server declares what the search output names | Responses only, per model, no fallback |
| hermes | names and first sentences inside `tool_search`'s description, shed to names, then one line per server | `tool_search` (BM25, stemmed) then `tool_describe` | a `tool_call` bridge, validated locally, schema on error | two calls per new tool; extra describes cost more than they saved for one tool |
| opencode | namespaces only | `search()` inside a JS runtime | code calling the tool | needs a JS runtime the model must write for |
| Claude Code | names, in a system message | `ToolSearch`: `select:a,b`, keywords, `+required` | natively (Anthropic `tool_reference`) | provider-specific |

This app takes Claude Code's **one search tool** (`select:` and keywords in
one call, full schemas back, so one round trip per new tool, not hermes'
two), hermes' **catalog budget ladder** and **bridge** (the only mechanism
every wire this app speaks can carry), and codex's and Claude Code's
**native loading** where a wire offers it (*Native loading*). One idea is
none of theirs: on a native wire, a result that names a follow-up tool loads
it, so the follow-up costs no search. The bridge is plain function tools on
every wire, so nothing before *Native loading* depends on a provider
feature, and every native request can step down to it.

## What is deferred

The plan (`tool_search::plan`) splits the assembled tool set in two: the
**eager** tools, sent whole on every request as today, and the **deferred**
ones, sent by name.

- **MCP tools — all of them**, when tool search is on. They are the bulk
  (a mean of 272 tokens a tool on GitHub's server, 1,638 for its largest),
  their number is unbounded, and the model reaches for them because the user
  asked about their subject — a cue the catalog's names answer.
- **The follow-up built-ins**, which only make sense after another tool's
  result points at them — **on a native wire only** (*Native loading*),
  where that result loads them:

  | tool | tokens | what points the model at it |
  | --- | --- | --- |
  | `bashsend`, `bashwait`, `bashkill`, `bashlist` (Windows: `powershellwait`, `powershellkill`, `powershelllist`) | 528 | a `bash` call that left a session running names its id and these tools |
  | `agentsend`, `agentoutput`, `agentkill`, `agentlist` | 436 | an `agent` launch's result and the agent's completion notice |
  | `taskget`, `tasklist` | 179 | the checklist `taskcreate` and `taskupdate` return |
  | `imagegen` (on a ChatGPT Codex sign-in) | 301 | the user asking for an image; the built-in `imagegen` skill |

  1,143 tokens, 1,444 with `imagegen`.
- **Never deferred**: `bash` (or `powershell`), `read`, `write`, `edit`,
  `agent`, `askuserquestion`, `skill`, `taskcreate`, `taskupdate`, and the
  two tool-search tools themselves. The rule: **a tool is deferred only when
  something the model reads will point it there when it needs it.** A tool
  the model must think of on its own — asking the user, delegating, planning,
  loading a skill — is not offered by anything else, and hiding it changes
  what the model does, not only what it costs: hermes' A/B of its clarify
  tool (our `askuserquestion`) fell from 18/18 runs using it to 7/18 once it
  was deferred, and a tool the model reaches for often costs more deferred
  than eager (hermes' connection tool went from 30.9k to 44–62k tokens a
  task, re-described over and over). `taskupdate` stays eager for the second
  reason: a model working through a checklist calls it every few steps.

The follow-up built-ins **ride** tool search; they never turn it on by
themselves. With no server, the bridge, its catalog and its round trips
would buy back under 1.5k tokens, and the weakest models are the ones that
stumble on a bridge.

And they defer only **where the wire loads them itself**
(`tool_search::native_wire`; the plan's `native`). There a `bash` result
that leaves a session running loads `bashwait` with it, so deferring costs
no search. On the bridge nothing but a search loads a tool, so each
follow-up would cost a `toolsearch` round and a wrapped call the first time
a session needed it, to save a few hundred tokens a request, and hermes'
A/B above shows what a deferred tool costs a weak model. There the
follow-ups stay in the request and only the MCP tools defer; `on` with no
server then defers nothing. A provider that refuses native
loading steps its requests down to the bridge (*When a wire refuses*), but
the set it was planned with stands: its follow-ups stay deferred, reached
by a search, until the backend is next rebuilt.

## When it is on

`tool_search::Mode`, the `/settings` **Tool search** row (`auto` / `on` /
`off`), seeded from `ALTER_ZERO_TOOL_SEARCH`:

- **`auto`** (the default) turns on when the MCP tools' schemas would take
  at least **10 % of the model's context window** (`AUTO_WINDOW_PERCENT`,
  the share Claude Code's own `auto` mode uses) **or 10,000 tokens**,
  whichever is less (`AUTO_MAX_TOKENS`), and 10,000 tokens when the window
  is unknown. The ceiling is what
  keeps a 1M window from carrying 100k tokens of schemas in every request
  before tool search would turn on. A small server stays eager: a round
  trip to load one of its four tools costs more than its schemas do.
  Claude Code itself defers MCP tools always unless told `auto`; here
  `auto` is the default because the bridge, all a generic wire has, costs
  a weak model more than a small server's schemas would.
- **`on`** defers whatever the plan can, with or without MCP.
- **`off`** sends every schema whole, as before.

The row is saved per directory like its neighbours
(`docs/config/per-directory-state.md`): `"tool_search": "on"` or `"off"`,
and nothing while it is `auto`. The variable takes the same three words, or
a boolean, for one run, and is never saved. The library's own default is
`off` (`LlmBackend::with_tool_search`): only the app turns it on.

The window `auto` weighs against is the one the session's model config was
resolved with (`ModelConfig::context`, the `ALTER_ZERO_CONTEXT_WINDOW`
override first). One the startup probe learns later rebuilds the backend so
`auto` decides again, as the window already does on Ollama's wire, where a
request sends it.

Turning it on or off, like a server connecting, changes the tool set, so it
rebuilds the backend's (`LlmBackend::tools_changed`); nothing else does.

## The catalog

The deferred tools' names ride the `<system-reminder>` as its **last**
section, after the MCP servers' instructions (`tool_search::catalog_section`,
composed at the boundary beside them, `Session::sync_listings`, from the
backend's own deferred set, `ReplySource::deferred_tools`): a server that
connects re-renders the reminder from that section on, as the instructions
already do, and nothing ahead of it. The boundary reads that set only when
the build can have deferred anything (`ModelSession::tool_search_may_defer`):
on `auto` that takes an MCP tool, and servers connect after the first frame,
so a launch never assembles the tool set before that frame to find nothing
to list (`docs/performance/startup.md`). Its header says what to do with a
name, in words that hold on every wire — how a loaded tool is then called
comes with its schema (*`toolsearch`*), so a request that steps down from
native loading to the bridge changes nothing in the reminder:

```
Deferred tools — listed by name; their schemas are not loaded. Load one with
tool search (query "select:<name>[,<name>…]", or keywords) before calling it.
An MCP tool's full name is mcp__<server>__<tool>; select takes either name.

built-in: agentkill, agentlist, agentoutput, agentsend, bashkill, …
github: actions_get, actions_list, add_issue_comment, …
```

**One line a group**: the built-ins first (`built-in`, `BUILTIN_GROUP`),
then each server by name, its tools by their **short names** (the name on
the server, `add_issue_comment`, without the `mcp__github__` every one of
them shares), sorted, so the section is byte-stable for a given set. The
MCP sentence (`CATALOG_MCP_NAMES`) is there only when an MCP tool is. With
GitHub's 96 tools the section is 513 tokens where one full name a line was
853; opencode lists its tools by namespace for the same reason. Over its
budget (`tool_search::catalog_budget`: 5 % of
the window, at most 16,000 characters — about 4,000 tokens — hermes'
figure) a server's line gives way to **its count and the search that finds
its tools** (`github: 96 tools — find them with tool search "+github …"`),
largest server first, until it fits, and only where that line is the
shorter; the built-ins always keep their names. A name the catalog does not
show is still found by a keyword search, which reads the live set.

`/context` counts the catalog where its tools belong
(`docs/context/context-usage.md`): a deferred tool is offered all the same,
named rather than described, so a server's line counts in the **MCP tools**
row as a part of its own (`github · 96 tools deferred`, beside a server
whose schemas the request carries) and the built-ins' line in the **System
tools** row; the header goes with the MCP tools when the catalog names any.
It reads the section back with `tool_search::catalog_groups`, which takes
only a whole catalog — its own header, then nothing but group lines to the
reminder's end — so an MCP server's instructions, just ahead of it, can't
pose as one by quoting the header.

## `toolsearch`

```json
{ "query": "select:mcp__github__list_issues,mcp__github__get_issue" }
{ "query": "pull request review", "max_results": 5 }
{ "query": "+github comment" }
```

- `select:a,b` loads exactly those names (case-insensitive), in that order.
  A name is a full name or, as the catalog lists it, a **short name**: an
  MCP tool's name on its server (`select:list_issues`). A short name two
  servers' tools share loads neither; the answer names both full names to
  choose from.
- Otherwise the words rank every deferred tool (`tool_search::search`):
  BM25 over its name split into words (`list_issues` → `list`, `issue`,
  a camel-case step and a plural folded too), its server's name and its
  description, a word weighing 3 in the tool's own name, 2 in its server's
  and 1 in its description, so `issues` finds `list_issues` before a tool
  that only mentions issues, and `github` finds `github_sync` before every
  tool of a server named `github`. A query that is a tool's own or full
  name, word for word, ranks that tool first. A word of three letters or
  more also matches a longer word it begins (`repo` finds `repository`). A
  word written `+word` must appear in the full name: `+github comment`
  searches GitHub's tools for comments. `max_results` defaults to 5, at
  most 20.
- The answer is the tools' schemas, one `<function>` element each — the
  shape Claude Code's own search answers in — followed by how to call them
  through the bridge. A native wire sends neither: it renders the same
  answer as its own loading (*Native loading*).

  ```
  <functions>
  <function>{"description":"List issues in a GitHub repository…","name":"mcp__github__list_issues","parameters":{…}}</function>
  </functions>
  Call a loaded tool through toolcall by its full name: {"name": "<tool>", "arguments": {…}}.
  ```

  What `select:` could not load follows, a line a name: `"list_issues"
  names more than one tool: mcp__github__list_issues,
  mcp__gitlab__list_issues. Select one by its full name.`, or `No deferred
  tool is named "list_issue". Nearest names: mcp__github__list_issues, …`,
  the three tools its words rank highest. A search that loads nothing fails
  with those lines, or, for keywords, by pointing at the catalog. On a
  native wire a search that loaded something answers with its loads alone,
  so the lines reach the model only when nothing loaded (*Native loading*).
  Nothing runs, so there is no permission gate, as for `skill`.
- The cell is `● ToolSearch(select:mcp__github__list_issues)` over `⎿
  Loaded 1 tool: list_issues` — what loaded, by the short names the catalog
  lists — or `⎿  No matching tools`; the schemas are what the model reads
  (`ToolOutcome::context`), never what the transcript shows.

Loaded schemas are **tool results**: they sit at the conversation's
frontier, where every new byte goes (`docs/llm/prompt-caching.md`), and the
tool set, the system prompt and the reminder ahead of them never change. A
load busts nothing.

## `toolcall`

```json
{ "name": "mcp__github__list_issues", "arguments": { "owner": "linuztx", "repo": "alter-zero" } }
```

A deferred tool is called through `toolcall`, because its name is in no
request's tool list. **The loop unwraps it at one seam**, the top of
`run_agent`'s tool round, before anything else reads the call
(`tool_search::unwrap_call`): the `PreToolUse` hooks, the permission gate
and auto mode's classifier, the cell, the group line, the rollout and the
classifier's task log all see `mcp__github__list_issues` with its own
arguments — the call the model meant. A hook matching `mcp__github__.*`
matches, a standing rule allowing the tool allows it, and the cell reads
`● github - list_issues (MCP)` as if the tool had been offered whole.

- The inner `arguments` are kept **verbatim** (the raw JSON text inside the
  wrapper), so a replay never re-serialises the model's object. A model
  that sends them as a JSON string (`"arguments": "{\"owner\":…}"`) is
  read as if it had sent the object.
- A call the seam cannot unwrap runs as `toolcall` itself and fails red,
  saying why: an unknown name (load it with `toolsearch`; the catalog lists
  them), a recursive one (`toolsearch` and `toolcall` are not deferred), an
  `agent` launch (never deferred, and its launches run on the round's own
  path, which records a direct call, so a wrapped one could not replay as
  the model wrote it), or
  missing required arguments — **with the tool's schema in the error**, so a
  model that guessed the arguments from a name repairs the call in one round
  (hermes' validation-with-schema). Only the schema's top-level `required`
  keys are checked here; the tool still checks the rest, as it always has.
- A deferred tool called **by its own name**, skipping the bridge, still
  runs: routing is by name, and the executors know every tool whether or
  not the request offered it.

### What is recorded, what is replayed

The model must read its own call back exactly as it wrote it: a later
request that replayed `mcp__github__list_issues` where the model had written
`toolcall` would show the model calling a tool the request does not offer,
and would miss the wire history's byte-for-byte prefix
(`llm::wire_history`) at the next human turn. So the round's announcement
(`StreamEvent::RoundCalls`) carries, beside the unwrapped call, the
**wrapper's verbatim arguments** (`RoundCall::via_toolcall`), and the record
keeps them (`ToolCall::via_toolcall`, omitted from a rollout when absent, so
an old rollout parses and a new one without bridged calls is byte-identical
to before). The context replay (`context::wire_tool_name`,
`context::reconstruct_arguments`) sends a record that has them as `toolcall`
with exactly those arguments; everything else about the record — its cell,
its result, its group — is the real tool's.

## Native loading

Two wires load a deferred tool themselves: the Messages API, where a search
result is a list of `tool_reference` blocks, and the ChatGPT backend's
Responses API, where the search is a `tool_search` tool of the wire's own
and its output declares the tools it found. On those the model calls a
loaded tool **by its own name**, as if it had been offered whole, and
`toolcall` is not offered. Everything above the wire is the bridge's — the
plan, the catalog, the `toolsearch` route and its answer, the record and its
replay — so the hooks, the gate and the cell see exactly what they see on
the bridge. What changes is how a request is **rendered**, and the renderer
derives all of it from the conversation it is handed: nothing new is
recorded, and a rollout replays on either.

### Which wires

`tool_search::native_wire` decides from the model's config alone:

- **Messages**: the `anthropic` wire on `api.anthropic.com`, for the models
  the API serves tool search on — Claude Opus, Sonnet and Haiku 4.5 and
  later, and every Fable and Mythos. Claude 3, Opus 4 and 4.1 and Sonnet 4
  keep the bridge.
- **Responses**: the `responses` wire on `chatgpt.com` or `api.openai.com`,
  for GPT-5.4 and later, the floor OpenAI documents. xAI's Responses API
  keeps the bridge: it serves no client-run search.
- Every other wire and host keeps the bridge: Chat Completions, Gemini
  (CloudCode), Ollama, a proxy in front of either API. Gemini requires a
  function response's name to match its call's, which the bridge satisfies
  by answering as `toolcall`.

Only a request that offers `toolsearch` and has deferred tools renders
natively: a summary's request offers no tools and renders as it always did.
A subagent's requests render on its own model's wire (*Subagents*).

### On the Messages API

| | rendered as |
| --- | --- |
| the tools | the eager tools as always, without `toolcall`, then every deferred tool whole with `"defer_loading": true`, which the API keeps out of the prompt until a result references it |
| a `toolsearch` result | a `tool_result` of `tool_reference` blocks, one per tool the answer loaded: `[{"type": "tool_reference", "tool_name": "mcp__github__list_issues"}]`; an answer that loaded nothing keeps its text |
| a result that names a follow-up built-in | its text, then a `tool_reference` per tool it named (*What a result loads*) |

The search tool is an ordinary tool on this wire, so its call and the calls
to what it loaded are ordinary `tool_use` blocks, read as they always were.
A deferred tool never carries `cache_control` (the API refuses the two
together); the breakpoints sit on the system prompt and the messages, never
on a tool. The API keeps the deferred definitions out of the cached prefix,
so a load busts nothing.

### On the ChatGPT backend

| | rendered as |
| --- | --- |
| `toolsearch` | `{"type": "tool_search", "execution": "client", …}`, with the same description and parameters: the wire's own search tool, run here |
| its call | a `tool_search_call` with the model's arguments as an object; the stream's `tool_search_call` items are read back as `toolsearch` calls |
| its result | a `tool_search_output` declaring the tools the answer loaded, in the default `functions` namespace, each `"defer_loading": true` — codex's own shape |
| a result that names a follow-up built-in | its `function_call_output`, then an `additional_tools` item declaring the tools it named |
| a call to a deferred tool | a `function_call` in the `functions` namespace, where every load puts it |

The tool set never changes: a load is an item at the conversation's
frontier, which the backend reads after everything it has cached. A
function call's namespace is derived, not kept: codex replays the one the
stream sent, and every tool this app loads lives in `functions`, the
namespace a call without one belongs to.

### What a result loads

Derived at render (`tool_search::native_loads`), in one pass front to back,
so what a result loads never depends on anything after it and a request
renders its history byte for byte as the one before did:

- A **`toolsearch` result** loads the tools its answer names — the
  `<function>` elements of the text the bridge would have sent.
- A **result that names a follow-up built-in** loads it, the first time it is
  named. A `bash` result for a session still running ends `bashsend types
  into it, bashwait waits for more, bashkill stops it`, so those three load
  with it and the model types into the session in its next round, not after
  a search; an `agent` launch names `agentoutput`, a stopped agent
  `agentsend`. The results read are those of the tools that point at a
  follow-up — `bash`, `powershell`, `agent`, `skill`, `taskcreate`,
  `taskupdate` and the follow-ups themselves — and a name counts only as a
  whole word, so a `read` of a file that mentions `bashsend` loads nothing.
  The bridge can't do this: a load there is a schema in a tool result, which
  only a search writes.

A tool the deferred set no longer has (its server went away) is dropped from
the loads rather than referenced: the Messages API refuses a reference to a
tool its request does not define.

`toolcall` stays offered on a native wire while the conversation holds a
call to it — a session that moved onto a native model mid-way, or stepped
down and back up — so a replayed bridged call names a tool its request
defines.

### When a wire refuses

Native loading is written to the APIs' documentation and codex's requests;
no live test has run it. A request a native wire refuses for one of tool
search's own fields — a 400 or 422 whose body names `tool_reference`,
`tool reference`, `defer_loading`, `tool_search`, `additional_tools` or
`namespace` — is sent again at once, **one step down**, and the client keeps
the step for the rest of the session (its clones share it: every turn and
fork of the backend; a model switch starts over):

1. **without the follow-up loads**, the least documented part — a
   `tool_result` mixing text with references, an `additional_tools` item —
   when the refused request had any;
2. **as the bridge**, `toolcall` back in the tools and every search result
   its text.

Nothing above the wire notices: the reminder's catalog names no wire's
mechanism, a search answers the same text either way, and a call the model
made natively to a deferred tool replays on the bridge as the ordinary call
it was.

## Subagents

A **fork** is offered the lead's very set, deferred tools and all, and
inherits the lead's reminder, catalog included: its requests share the
lead's cached prefix (`docs/agents/fork-agent.md`), and its `toolsearch`
answers from the lead's deferred set (`SubagentConfig::lead_deferred`).

A **fresh** agent, every other type, splits its own set the lead's way
(`subagent_tool_specs`, through `tool_search::plan`): the built-ins,
`skill`, `imagegen` and the MCP tools its type's `tools:` line allows, under
the session's **Tool search** row, against the model it runs on
(`agent_tool_split`). A type on the lead's model takes the lead's window and
wire. A type pinned to another (`model: …`) takes that model's wire and no
window, which the session never learned, so `auto` weighs its MCP tools
against the 10,000-token cap alone. What it leaves out is named in its own
catalog, the last section of its briefing as the lead's is last in its
reminder, so its view's `/context` reads it the same way. The launch, the
briefing and that page build the set through the one function, so the three
cannot disagree.

Its `toolsearch` and `toolcall` need no grant in its `tools:` line: a fresh
agent's deferred set holds only what the line let in. A fork's holds the
lead's, and the line still decides what the fork may run: a loaded tool its
type withholds is refused where the call runs, as one offered whole is.

## What it does not do (yet)

- **Compaction** (step 3). The catalog survives a compaction (it is in the
  reminder); the loaded schemas do not (they were tool results). The
  summary is to name the tools loaded before it, so one `select:` brings
  them back. And a server connecting mid-conversation is to append a
  catalog **delta** at the frontier instead of re-rendering the reminder,
  codex's and opencode's posture, so a connection busts no cache at all.

## Testing

`cargo test --lib llm::tool_search::` covers the pure core: the plan and its
threshold, the query grammar, the ranking, the catalog and its ladder, the
specs, the answer, the unwrap and its failures, and the catalog read back;
`context_usage::tests` counts it in the two tools rows. The seam is covered where it
lives: `llm::agent::tests` (a bridged call reaches the hooks, the gate and
the cell unwrapped), `app::tests::tools` (the record keeps the wrapper),
`context::tests` (the replay sends it back), `llm::backend::tests` (the set
defers the follow-up built-ins and offers the two tools on a native wire,
keeps them on the bridge; the library sends everything) and
`settings::tests` (the row cycles and saves).

Native loading: `llm::tool_search::` also covers the gate (each model
family and host), the loads (a search's names, a follow-up named once and
as a whole word, a vanished tool dropped) and the refusal test;
`llm::anthropic::` and `llm::responses::` render each row of their tables
and read the `tool_search_call` stream items; `llm::openai::` steps a
refused request down and keeps the step; `llm::backend::` hands the lead's
and a fork's client the deferred set.

Subagents: `llm::backend::tests` splits a fresh agent's own set (its
follow-ups on a native wire, never the lead's agent companions), briefs it on
what it defers and counts the split for its `/context`, lets a type whose
`tools:` line grants `bash` search without a grant of its own, and splits a
type pinned to another model against that model's wire and no window.
`tests/headless.rs`'s `a_subagent_searches_its_own_catalog_and_runs_the_tool`
has the lead hand the search to a fresh agent, whose request names `echo` in
its briefing instead of sending it, and whose `toolsearch` and `toolcall`
load and run it.

End to end, `tests/headless.rs`'s
`tool_search_names_an_mcp_tool_and_runs_it_through_the_bridge` runs the
binary with `ALTER_ZERO_TOOL_SEARCH=on`, a user MCP server that is an `sh`
script answering by id, and a stand-in Chat Completions provider whose
model searches `select:mcp__stub__echo`, then calls it through `toolcall`:
the first request offers the two tools and `bashlist` (the bridge keeps the
follow-ups) but not `echo`, the reminder names it, the search answers with
its schema, the call reaches the server, the next request replays
`toolcall` as written, and the tool set never changes.
Smoke phase `152-mcpsetting` searches `/settings` for `mcp`, which the
**Tool search** row's description matches too.

Offline, the demo's `tool-search` scenario (`docs/testing/dummy-backend.md`;
type `show me tool search`) plays one `toolsearch` call over six tools of a
GitHub and a Linear server, answered by the real `answer`:
`stream::tests::scenario` pins the cell, its `Loaded 2 tools:` line and the
schemas behind it, and smoke phase `189-toolsearch` drives it in the real
binary — the cell inline, the schemas only in Ctrl+D, the cell and not the
schemas in Ctrl+O.
