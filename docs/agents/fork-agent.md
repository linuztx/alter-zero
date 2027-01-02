# The `fork` agent type — a subagent that starts with the whole conversation

Every other agent type starts on a fresh context. The lead has to put
everything the agent needs into its prompt: the files it read, what it ruled
out, what the user asked for and how they want it done. For side work that
depends on what the conversation has already established, that briefing is
long, easy to get wrong, and paid for twice, once to write and once to read.

A **fork** is a copy of the lead. It starts with the lead's whole
conversation, on the lead's model, system prompt and tools, and carries out
one short directive on its own. Like any agent, its final message comes back
as the `agent` call's result:

```json
{"description": "Check the other callers", "subagent_type": "fork",
 "prompt": "Apply the same fix to the two other callers of parse_header and run their tests."}
```

`docs/agents/agent-tool.md` is the tool, and `docs/agents/subagents.md` is
where the other types come from. `/fork` (`docs/sessions/fork.md`) is the
user's version of the same idea: the *conversation* is copied, not an agent
launched.

## What codex does (findings)

Checked against `openai/codex` `codex-rs`:

- **Forked spawns.** `spawn_agent` takes `fork_turns` (multi-agent V2, default
  `all`) or `fork_context` (V1). `prepare_forked_history`
  (`core/src/agent/history.rs`) copies the parent's model-visible items into
  the child, the in-flight spawn call included.
- **The open call gets a synthetic answer.** History normalization
  (`core/src/context_manager/normalize.rs`) answers a call with no output with
  a deterministic `aborted`, so the request stays well formed.
- **A notice follows.** A developer message tells the child that it is a
  newly spawned agent, that the conversation before it is inherited context,
  that inherited tool calls are records whose live sessions and processes
  were not inherited, and to report its result to its parent.
- **Same model, tools and cache.** The child runs on the parent's model and
  reasoning effort, with the same tools and instructions (a test asserts
  them equal), under the parent's `prompt_cache_key`.
- **One level.** Only the child's final message reaches the parent, and V1's
  `max_depth` of 1 keeps a child from spawning.

## The type: `context: fork`

What makes an agent a fork is its type's `context: fork` key
(`subagents::AgentContext::Fork`, read by `AgentDefinition::forks`), not its
name. The built-in `fork` is a seeded file like `general-purpose` and
`explore` (`prompts/agents/fork.md`, `docs/agents/subagents.md`): a
description, comments that teach the keys, and the key itself:

```markdown
---
name: fork
description: A copy of you that starts with this whole conversation and carries out one directive on its own, returning a concise report. …
context: fork
---
```

```text
- fork: A copy of you that starts with this whole conversation … (Tools: *)
```

Any type may say it, and a `fork.md` edited to drop it starts fresh: the user's
file wins over the binary's copy, as for every built-in. Of a forking type's
other keys:

- **`model:`** is read as `inherit` (`subagents::parse_agent`). A fork runs on
  the model that has already read the conversation it copies; on another one
  the copy would be read afresh, at full price.
- **`tools:`** limits what the fork may **run**, not what it is offered: it is
  offered the lead's whole set whatever the key says, for the cached prefix
  (*The run* below), and the executor refuses the rest as it does for every
  type (`docs/agents/subagents.md`).
- **The body** is a standing directive rather than a system prompt (`Fork {
  directive }`): the lead's prompt heads the copy, so the body rides in the
  fork's reminder after the note (*The launch*). The built-in has none.

`context:` is ignored on a plugin's agent, which keeps starting fresh: the key
is this app's, not one a plugin's agent files define.

## The launch (`llm::backend::run_agent_calls`)

`run_agent` pushes the round's assistant message, with every call it made,
before it hands the round's `agent` calls to its launcher. The launcher now
receives the message list as well (`run_agents(messages, calls)`). A fork's
list is built from it by `fork_messages`:

1. **The lead's messages**, exactly as sent. Cloning them copies no text:
   message text and tool arguments are shared `Arc`s.
2. **A result for every call** in that last assistant message, in order, all
   with the same text: `[Not run in this fork: the agent that forked you gets
   its result.]` A provider rejects a call left without a result, and one text
   for all keeps the forks launched by one round identical up to their
   directives.
3. **The fork note** (`prompts/fork.md`) as a `<system-reminder>`, with the
   type's directive, when its file has one, as a second section: the agent
   is a fork, the conversation above is inherited context whose requests and
   approvals were the lead's, the calls above are history whose shells and
   agents are the lead's, messages that arrive while it works steer the same
   directive, and its final message is its report, as is its answer to a
   follow-up. It is the fork's briefing (`SubagentConfig::briefing_for`),
   so the launch that sends it and the session view that shows it read one
   answer.
4. **The directive**, the call's `prompt`.

A result is added only for a call nothing has answered yet: the launcher is
handed the round before any of its calls has run, but a list that already
answers one is not answered twice.

Nothing else changes: the fork is registered, announced and awaited like any
agent, runs in the background by default, and settles into the roster.

## The run (`llm::backend::spawn_subagent_run`)

A fork runs like any agent, with these differences:

- **The lead's tools.** It is offered the lead's exact tool set
  (`SubagentConfig::lead_specs`, the backend's assembled `ToolSet` shared by
  handle), not `subagent_tool_specs`. The tools array is part of the prefix a
  provider caches, and a fork offered a different set would miss it. When
  the lead's MCP tools are deferred, its `toolsearch` loads from the lead's
  catalog (`SubagentConfig::lead_deferred`, `docs/tools/tool-search.md`).
- **The lead's refusals.** What it is offered is not all it may do. The
  executor refuses, as recoverable errors, what belongs to the lead: launching
  an agent (the `run_agents` closure, as for every agent), the agent
  companions (as for every agent), and, through `fork_refusal`,
  `askuserquestion` (a fork can't stop to ask the user; it decides, or says
  in its report what needs deciding), the task tools (the checklist is
  the lead's), and persistent mode's `current_time`, `sleep` and
  `send_message_to_user_async` (the mode is the lead's too, and a fork reports
  back rather than waits or tells the user anything itself:
  `docs/llm/persistent-mode.md`). Whatever
  its type's `tools:` leaves out is refused too, by the allowlist check every
  agent's calls go through.
- **The lead's model and prompt.** The definition inherits (a forking type's
  `model:` is read as `inherit`), so the client is the lead's, with its
  thinking level, speed tier and cache-affinity key, and with persistent mode
  off, whatever the lead's is. The system message is the lead's own, the
  first of the inherited messages, with no subagent note: the fork note says
  what the subagent note would.

A follow-up through `agentsend` continues a fork over its own list with the
same tools, because the continuation resolves the type again. Only a launch
reads the lead's tool set (`LlmBackend::subagent_config`): what the session
view reads of a type, which the boundary does before the first frame, goes
through `subagent_brief`, which carries none, so the set is still assembled
when a turn first needs it (`docs/performance/startup.md`).
`SubagentStart` and `SubagentStop` fire with the type's name as `agent_type`
(`fork` for the built-in).

## Prompt caching

A fork's first request shares with the lead's last request the system
prompt, the tools and every message the lead sent; only the round's assistant
message and what follows it are new. Breakpoint ③ (the previous request's
frontier, `docs/llm/prompt-caching.md`) falls where the lead's last request put
its moving breakpoint, so the fork reads the cache the lead just wrote. On a
provider that caches by prefix alone, forks launched by one round share
everything up to their directives.

## The session view

The view's Ctrl+D shows what the fork was sent that the lead's view does not:
the lead's system prompt (`ReplySource::agent_system_prompt`) and the fork
note, with its type's directive, as its reminder (`agent_system_reminder`),
then the fork's own run from its directive on. The inherited conversation is
the lead's, on the lead's Ctrl+D.
The `/context` page counts the lead's tools (`agent_tool_definitions`), and
the footer gauge measures the fork's requests, which include what it inherited
(`docs/agents/agent-context-gauge.md`).

## Known divergences from codex

- **No `fork_turns`.** A fork inherits the whole conversation, codex's V2
  default. A lead that wants an agent to know less launches another type.
- **Forks don't nest.** No agent launches agents here. Codex's V1 stops at the
  same depth.

## Testing

- `src/subagents.rs`: `context: fork` in any case forks and any other value
  starts fresh, a file named `fork` is what its context says, a fork's body
  is its directive and not a prompt, its `model:` is ignored and its
  `tools:` kept.
- `src/llm/subagent.rs`: `fork.md` is seeded and recorded with the other
  defaults, the embedded copy parses as a fork with every tool, and a user's
  `fork.md` that drops the key is an ordinary type the built-in does not join
  beside.
- `src/llm/agent.rs`: the launcher is handed everything sent, then the round's
  assistant message, with no result yet.
- `src/llm/backend.rs`: `fork_messages` (the parent kept as it was, one
  result per open call with one text, the note and the directive last,
  siblings differing only in the directive, a call already answered not
  answered again), the view's prompt, reminder, tools and model, a type that
  forks under another name (the lead's prompt and tools, its directive after
  the note) beside a `fork.md` that starts fresh, and three launches against
  a loopback provider: the request a fork sends (the lead's tools and
  conversation, the note, the directive), the refusals of `askuserquestion`
  and a task tool, and a type's `tools:` refusing `bash` to a fork offered
  the lead's whole set.
- `src/llm/tools.rs`: the `agent` description still fits its budget and says
  which type sees the conversation.
- Smoke phase 100 seeds `fork.md` with its `context: fork` line.
- Smoke phase `182-forkagent.sh` drives the real backend against a loopback
  stub: the lead launches a `fork` with a directive that leaves out a codeword
  said a turn earlier, and the fork's answer names it. The fork's request
  opens with the lead's last one, message for message, on the same model and
  tools in the same order, then the launching message with its call
  answered, the fork note in a `<system-reminder>`, and the directive.
