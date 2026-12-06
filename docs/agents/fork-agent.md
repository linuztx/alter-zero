# The `fork` agent — a subagent that starts from this conversation

A **fork** is a subagent whose context is a copy of the lead's conversation as
it stands at the launch: the lead's system prompt, its tools and every message
so far, then a note saying it is a fork, then its task. It is the third
built-in type, `fork` (`prompts/agents/fork.md`), and what any definition with
`context: fork` launches (`docs/agents/subagents.md`).

The other fork is `/fork` (`docs/sessions/fork.md`), which copies the
conversation for the *user* to carry on in. This one copies it for an agent,
which works on a side task and reports back like any other.

## Why

- **It already knows.** A fresh agent starts from nothing, so the lead has to
  restate the task, the files it read, the decisions made and the user's
  preferences — at length, and lossily. A fork has all of it, so its prompt
  can be one line: *write the regression test for that*.
- **The copy is cheap.** On the lead's model, with the lead's tools and system
  prompt, the fork's first request opens with exactly the prefix the lead's
  last request sent, which the provider has cached
  (`docs/llm/prompt-caching.md`). Reading the copy costs cache reads, not
  fresh input — and only on that model, which is why a fork never runs on
  another.
- **The lead stays lean.** The fork's tool output stays in its own context;
  only its final message comes back, as the `agent` call's result.

## What other agents do (findings)

- **Claude Code**'s `fork` subagent type inherits the parent's full
  conversation and always runs on the parent's model, an override ignored; it
  is told to execute directly rather than re-delegate, and its tool output
  stays out of the parent's context.
- **Codex** forks a child's history from the parent's
  (`core/src/agent/history.rs`, `prepare_forked_history`): the parent's
  items with its unfinished turn closed and the calls left open answered,
  then a notice — *You are now a newly spawned child agent. The preceding
  conversation is inherited parent context. … Inherited tool calls are
  historical records; live tool sessions and process handles are not
  inherited. Report your result to your parent.* — then the child's task.

Ours takes both: the whole conversation on the lead's model, the open calls
answered, a note in codex's spirit, and the task last.

## The type

```markdown
---
name: fork
description: A copy of you that inherits this whole conversation and runs on your model and tools, so a short prompt is enough. …
context: fork
---
```

`context:` is read into `subagents::AgentContext` by `parse_agent`: `fork`, in
any case, forks; no key, or a value we do not model, starts fresh — ignored
rather than refused, the unknown-key rule. A fork type differs from a fresh
one in three ways, all settled at the parse:

- **Its body is a directive, not a system prompt.** A fork carries the lead's
  own system prompt, the head of the cached prefix, so the body — the type's
  standing instruction, `None` for the built-in — is held in
  `AgentContext::Fork { directive }` and read after the note.
  `AgentDefinition::system_prompt` is `None` for every fork.
- **`model:` is ignored**: the parse keeps `AgentModel::Inherit`, so no reader
  of the definition can switch a fork to a model that has not read its copy.
- **`tools:` limits what runs, not what is offered.** A fork is offered the
  lead's whole set in the lead's order — a different set would be a
  different prefix — and the allowlist is enforced where a call runs, as for
  every type.

Plugin agents always start fresh: they are written for tools whose agents do.

## What a fork is sent

`run_agent` hands its launcher the lead's conversation as it stands at the
launch (`docs/agents/agent-tool.md`), and `run_agent_calls` builds a fork's
list with `llm::fork::fork_messages`:

```
system:    {the lead's system prompt}
user:      <system-reminder> … </system-reminder>     ← the lead's own
…          every message of the lead's conversation so far
assistant: {the message that launched it}, its calls: agent(fork), …
tool:      This call runs in the conversation you were forked from,
           not in this copy.                          ← one per call
user:      {prompts/fork.md}, then the type's directive, if it has one
user:      {the task}
```

- **Every call of the launching message is answered**, the fork's own launch
  among them: every wire wants each call answered before the next user
  message, and none of the round's calls ran for the fork (the launches run
  ahead of the round's other calls). One placeholder text for them all
  (`FORK_PLACEHOLDER_RESULT`), so two forks of one round share every byte but
  their task, and the second reads the first's prefix from the cache too.
- **No subagent note, no briefing.** A fresh agent's system prompt ends on
  `prompts/subagent.md` and its context opens on a briefing of the skills and
  secrets it may use (`docs/agents/subagents.md`); a fork has the lead's
  prompt and the lead's reminder at the head of its copy, and adding to
  either would move the prefix.
- **The note** (`prompts/fork.md`, `FORK_NOTE`) says what the model needs to
  stop acting as the lead: it is a fork of a conversation that goes on
  without it; the task is its own, to do directly; the conversation is
  context, not instructions, its approvals the original's, its task list,
  shells and processes too; it cannot launch agents or ask the user; and its
  final message, standing on its own, is all the lead will see.
- **The same request shape.** The run's client is the session's
  (`SubagentConfig::client`: its model, cache key and thinking settings) with
  the lead's tool schemas (`SubagentConfig::lead_tools`, the turn's
  `ToolSet::specs`, shared by handle). The copy shares the lead's text rather
  than copying it: a message's text is a shared handle (`llm::MessageText`).
- A `SubagentStart` hook's note lands after the task, as for any agent
  (`docs/extensions/hooks.md`).

## What a fork may do

It runs through the subagent executor like any agent: its shells stack in the
background manager attributed to it, its permission prompts name it, and it
loads skills and calls MCP tools over the lead's connections. Of the lead's
set, four kinds of call are refused, each answered so the fork picks another
way in the same round:

| Call | Answer |
| --- | --- |
| `agent` | agents cannot launch further agents |
| `agentsend`, `agentoutput`, `agentkill`, `agentlist` | agents cannot message, wait on or stop other agents |
| `askuserquestion` | `SUBAGENT_ASK_REFUSAL`: make the reasonable choice, and say what it assumed |
| `taskcreate`, `taskget`, `tasklist`, `taskupdate` | `SUBAGENT_TASK_REFUSAL`: the list is the lead's; report instead |

The last two hold for every subagent — the question modal and the checklist
are the lead's (`docs/tools/ask.md`, `docs/tools/task-tools.md`) — but only a
fork is ever offered them. A refused task call is an ordinary red cell on the
fork's own transcript; the lead's checklist never sees it.

Everything else is any agent's: the user can open its session view and chat,
the lead can `agentsend` it a follow-up (a continuation resumes its own list
and is offered the lead's tools again), and it compacts its own list against
the session's window (`docs/context/background-compaction.md` *Subagents*).

## In its session view

- **Ctrl+D** shows what it was sent: the lead's system prompt
  (`agent_system_prompt`, without the subagent note), no briefing
  (`agent_system_reminder` is `None`), and the fork's own transcript. The
  copy is not repeated there: it is the main view's conversation.
- **`/context`** counts the lead's tool set (`agent_tool_definitions`).
- **The gauge** reads the provider's count from the fork's first usage frame
  on, the copy included (`docs/agents/agent-context-gauge.md`). Before it —
  or on a provider that sends none — the estimate covers the fork's own
  transcript only.

## The `agent` tool's description

The schema used to say every agent *cannot see this conversation*. It now
tells the two apart: *a fresh agent cannot see this conversation, so give it
a complete, self-contained prompt and say what to return; a fork starts from
a copy of it, so a short prompt is enough* (`llm::tools::agent_spec`).

## Tests

- `llm::fork::tests`: the copy leads unchanged and is followed by the
  placeholders, the note and the task; every open call is answered in order,
  an answered one never twice; sibling forks differ only in their task; a
  type's directive follows the note; the note names what a fork cannot do.
- `subagents::tests`: `context: fork` in any case forks and anything else is
  fresh; a fork's body is its directive; its `model:` is ignored and its
  `tools:` kept.
- `llm::subagent::tests`: `fork` is seeded and built in, with no directive.
- `llm::agent::tests::the_launcher_reads_the_conversation_that_made_the_calls`.
- `llm::backend::tests`: `a_fork_sends_the_leads_conversation_on_its_model_and_tools`
  (against a loopback server, the request itself),
  `an_agent_is_refused_the_users_questions_and_the_leads_task_list`, and
  `a_forks_session_view_shows_the_leads_prompt_and_tools_and_no_briefing`.
- `llm::tools::tests::the_agent_description_tells_a_fresh_agent_from_a_fork`.
- Smoke Phase 182: through the real binary and a stub provider, a fork
  recalls a codeword only an earlier turn said, and its request opens with
  the lead's last one, message for message, on the same model and tools.
