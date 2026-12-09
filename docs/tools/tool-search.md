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
model asks for it. The same session's tool definitions drop to **4,486
tokens (−85 %)**: the eager tools, a `toolsearch` tool (117), a `toolcall`
tool (77) and a catalog of names (876). Loading two tools for the first time
costs ~840 tokens once, and one extra model round trip.

Code: `src/llm/tool_search.rs` (the pure core: the plan, the query, the
ranking, the catalog, the specs, the unwrap), `src/llm/backend.rs` (the tool
set and the two routes), `src/llm/agent.rs` (the unwrap seam),
`src/app/tools.rs` and `src/context.rs` (the record and its replay),
`src/settings.rs` (the row), and at the boundary `src/tui/models.rs` (the
build and the catalog) and `src/tui/config.rs` (the variable).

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
**native loading** where a wire offers it (*Later*). Plain function tools
everywhere is what makes step 1 portable: nothing below depends on a
provider feature.

## What is deferred

The plan (`tool_search::plan`) splits the assembled tool set in two: the
**eager** tools, sent whole on every request as today, and the **deferred**
ones, sent by name.

- **MCP tools — all of them**, when tool search is on. They are the bulk
  (a mean of 272 tokens a tool on GitHub's server, 1,638 for its largest),
  their number is unbounded, and the model reaches for them because the user
  asked about their subject — a cue the catalog's names answer.
- **The follow-up built-ins**, which only make sense after another tool's
  result points at them:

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
themselves. Once the model already has the search tool for an MCP server,
deferring them costs nothing new; with no server, the bridge, its catalog
and its round trips would buy back under 1.5k tokens, and the weakest
models are the ones that stumble on a bridge.

## When it is on

`tool_search::Mode`, the `/settings` **Tool search** row (`auto` / `on` /
`off`), seeded from `ALTER_ZERO_TOOL_SEARCH`:

- **`auto`** (the default) turns on when the MCP tools' schemas would take
  at least **10 % of the model's context window** (`AUTO_WINDOW_PERCENT`),
  or 10,000 tokens when the window is unknown (`AUTO_FALLBACK_TOKENS`) —
  Claude Code's own threshold. A small server stays eager: a round trip to
  load one of its four tools costs more than its schemas do.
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
name:

```
Deferred tools — listed by name; their schemas are not loaded. Load one with
toolsearch (query "select:<name>[,<name>…]", or keywords), then call it
through toolcall.

agentkill
…
mcp__github__add_issue_comment
…
```

One name a line, sorted, so the section is byte-stable for a given set. Over
its budget (`tool_search::catalog_budget`: 5 % of the window, at most 16,000
characters — about 4,000 tokens — hermes' figure) a server's names give way
to **one line for the server** (`mcp__github__* — 96 tools; search them with
toolsearch`), largest server first, until it fits; the built-ins always keep
their names. A name the catalog does not show is still found by a keyword
search, which reads the live set.

## `toolsearch`

```json
{ "query": "select:mcp__github__list_issues,mcp__github__get_issue" }
{ "query": "pull request review", "max_results": 5 }
{ "query": "+github comment" }
```

- `select:a,b` loads exactly those names (case-insensitive), in that order.
- Otherwise the words rank every deferred tool (`tool_search::search`):
  BM25 over its name split into words (`list_issues` → `list`, `issues`) and
  its description, a name hit weighing three times a description hit, so
  `issues` finds `list_issues` before a tool that only mentions issues. A
  word written `+word` must appear in the name: `+github comment` searches
  GitHub's tools for comments. `max_results` defaults to 5, at most 20.
- The answer is the tools' schemas, one `<function>` element each — the
  shape Claude Code's own search answers in — followed by how to call them:

  ```
  <functions>
  <function>{"description":"List issues in a GitHub repository…","name":"mcp__github__list_issues","parameters":{…}}</function>
  </functions>
  Call a loaded tool through toolcall: {"name": "<tool>", "arguments": {…}}.
  ```

  A name `select:` does not know, or a search with no hit, says so and
  points at the catalog. Nothing runs, so there is no permission gate, as
  for `skill`.
- The cell is `● ToolSearch(select:mcp__github__list_issues)` over `⎿
  Loaded 1 tool`, or `⎿  No matching tools`; the schemas are what the model
  reads (`ToolOutcome::context`), never what the transcript shows.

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
  them), a recursive one (`toolsearch` and `toolcall` are not deferred), or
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

## What it does not do (yet)

- **Subagents** keep every schema eager. A subagent starts on a fresh
  context with its own tool set (`subagent_tool_specs`) and its own
  briefing; deferring there is the same plan applied to that set, after the
  lead's has proved itself. A **fork** is offered the lead's very set and
  inherits its reminder, so it searches and calls like the lead.
- **Native loading** (step 2). On the Responses wire, codex's
  `{"type":"tool_search","execution":"client"}` with the loaded tools
  declared by the search output's namespaces (`defer_loading: true`), gated
  per model like codex's `supports_search_tool`; xAI and OpenAI reserve the
  name `tool_search`, which `toolsearch` already avoids. On the Anthropic
  wire, `defer_loading` with `tool_reference` results — to be checked
  against the current API before it is built. Native loading needs no
  `toolcall`: the provider declares the tool, and the model calls it by
  name. Chat Completions, Gemini (CloudCode) and Ollama keep the bridge;
  Gemini requires a function response's name to match its call's, which
  the bridge satisfies by answering as `toolcall`.
- **Compaction** (step 3). The catalog survives a compaction (it is in the
  reminder); the loaded schemas do not (they were tool results). The
  summary is to name the tools loaded before it, so one `select:` brings
  them back. And a server connecting mid-conversation is to append a
  catalog **delta** at the frontier instead of re-rendering the reminder,
  codex's and opencode's posture, so a connection busts no cache at all.

## Testing

`cargo test --lib llm::tool_search::` covers the pure core: the plan and its
threshold, the query grammar, the ranking, the catalog and its ladder, the
specs, the answer, the unwrap and its failures. The seam is covered where it
lives: `llm::agent::tests` (a bridged call reaches the hooks, the gate and
the cell unwrapped), `app::tests::tools` (the record keeps the wrapper),
`context::tests` (the replay sends it back), `llm::backend::tests` (the set
defers the follow-up built-ins and offers the two tools; the library sends
everything) and `settings::tests` (the row cycles and saves).

End to end, `tests/headless.rs`'s
`tool_search_names_a_follow_up_tool_and_runs_it_through_the_bridge` runs the
binary with `ALTER_ZERO_TOOL_SEARCH=on` against a stand-in provider whose
model searches `select:bashlist`, then calls it through `toolcall`: the
first request offers the two tools and not `bashlist`, the reminder names
it, the search answers with its schema, the call runs as `bashlist`, the
next request replays `toolcall` as written, and the tool set never changes.
Smoke phase `152-mcpsetting` searches `/settings` for `mcp`, which the
**Tool search** row's description matches too.
