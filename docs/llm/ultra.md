# `ultra` — a level that delegates

> The ladder it tops and the modes a request carries are
> `docs/llm/reasoning.md`; the page it is chosen on is
> `docs/slash-commands/effort.md`; its sibling, the other mode codex lists as
> an effort, is `docs/llm/persistent-mode.md`; the agents it launches are
> `docs/agents/agent-tool.md`.

Several ChatGPT models list `ultra` above `max`. It isn't a deeper level: it
has the model split work among subagents without being asked, each thinking a
step below `max` on most models. It suits a big job that divides; one hard
problem is better off at `max`.

## What codex does

Read out of `openai/codex` (`codex-rs`):

- **The request never says `ultra`.** The API answers 400 to it. Codex sends
  the record's `multi_agent_reasoning_effort` if the model lists that level,
  else `max`, else the highest other level, else `medium`
  (`ModelInfo::resolve_reasoning_effort`).
- **It is an instruction.** At `ultra` the conversation is told that proactive
  delegation is active; at every other level, that no agent is to be launched
  unless asked for.
- **It is the conversation's.** It is never saved as the default: the level
  that was the default stays so. The key that raises the level stops before it.
- **A subagent inherits the level**, and may launch agents of its own.

## What we build

| | |
| --- | --- |
| what it runs at | `ReasoningSupport::ultra_effort`, resolved by codex's rule as the record is read (`models::ultra_effort`) and kept with the ladder in `config.json`, the model cache and the rollout |
| the request | `ReasoningSupport::requested` turns the mode into the level before the config is built, so the backend, a `/compact` and a subagent all run at it |
| the instruction | `llm::ultra`, recorded as a cell-less note by `App::note_turn_modes` |
| how long it lasts | `ReasoningSupport::lasting` |

A ladder with an `ultra` and no `ultra_effort` is another provider's, a
gateway's say. There it is a level like any other: sent by its name, saved,
and on Ctrl+T's cycle. The same shape in a ChatGPT model's saved ladder is a
file from before the level was kept, so the startup probe asks once; until it
answers the request carries `max` (`responses::accepted`), as every model
listing `ultra` takes it.

### What the model is told

One note, `Multi-agent mode`, ahead of the message that opens the turn:
codex's instruction (`prompts/ultra_mode.md`) once, and its withdrawal at the
first turn after the level was left. What is owed is derived from the notes
the context holds, a compaction puts the instruction back, and no summary
reads it, all as persistent mode's are (`app::mode_notes`). Only the main
agent is told, since an agent here can't launch others. Persistent mode stands
in for the level under it, so turning that on withdraws the instruction too.

### Choosing it, and how long it lasts

`/effort` offers it, and the toast adds codex's words for the cost: `Thinking:
ultra — Maximum reasoning with automatic task delegation · highest usage`.
Ctrl+T passes it by, and steps out of it to the start of the cycle.

| | |
| --- | --- |
| a new session, `/clear`, `/archive` | the level under it: the last one chosen, else the model's default |
| `/resume`, `--continue`, `/fork` | `ultra`, from the conversation's `model` record |
| a `/model` pick | the model's default, as for any level |
| a `config.json` that says `ultra` | the model's default. An older build saved it |

## Not built

- **Codex's rule for the other levels**, that no agent is launched unless
  asked for. Here the model decides at every level, from the `agent` tool's
  description; `ultra` presses it to. So the withdrawal ends the instruction
  and forbids nothing.
- **Codex's warning** when a session allows eight agents or more at once. There
  is no such limit here, so the toast states the cost every time.

## Verified live

On 2026-12-31, against a signed-in ChatGPT account: seven models listed
`ultra`, six of them naming `xhigh` for it and `gpt-6-sol` nothing, so `max`.
Asked to audit four independent modules, with no word about agents,
`gpt-6.3-astra` at `ultra` launched three at once and reviewed the fourth
itself; at `max` it had launched none three minutes into the same request.

## Testing

The level it runs at is `llm::models::tests`; the request, the lasting level
and the cycle `llm::reasoning::tests`; the files `llm::settings::tests` and
`llm::model_cache::tests`; the note `llm::ultra::tests`, and across turns, a
compaction and persistent mode `src/app/tests/ultra.rs`. Phase 223 drives the
binary against a stub and reads the screen, `config.json` and the requests.
