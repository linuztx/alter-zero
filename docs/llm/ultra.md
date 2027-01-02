# `ultra` — the thinking level that delegates

> How a model's levels are found and ride a request is
> `docs/llm/reasoning.md`, and the page that chooses one is
> `docs/slash-commands/effort.md`. The other of codex's modes that a ChatGPT
> model lists as a level is `docs/llm/persistent-mode.md`. The agents this one
> launches are `docs/agents/agent-tool.md`.

Several ChatGPT models list `ultra` above `max`. It is not a deeper level: it
has the model hand parts of a job to subagents without being asked, and on most
of these models everything then thinks at `xhigh`, a step below `max`. It suits
a big job that divides. One hard problem is better off at `max`.

## What codex does (findings)

Read out of `openai/codex` (`codex-rs`), the reference this ports:

- **A request never says `ultra`.** The API answers it with a 400 that names
  `none` to `max`. codex sends the level the record names for it,
  `multi_agent_reasoning_effort`, where the model lists that one, else `max`,
  else the highest other level, else `medium`
  (`ModelInfo::resolve_reasoning_effort`).
- **It is an instruction.** At `ultra` the conversation is told that delegation
  is active, and at every other level to launch no agent unless asked to
  (`prompts/src/model_messages/multi_agent.rs`). A record may word either itself
  (`model_messages.multi_agent.mode`), and none does: not in the catalog codex
  ships with, nor in the live listing on 2026-12-31.
- **It is the conversation's.** It is never saved as the default, and the key
  that raises the level refuses to step into it. The picker calls it `For
  demanding work using multiple agents · highest usage`.
- **A subagent** inherits the level, and may launch agents of its own.

## What we build

| | |
| --- | --- |
| which level it is | `ReasoningSupport::ultra_effort`: what a request asks for in its place, by codex's rule, resolved as the record is read (`llm::models`) and kept with the ladder in every file. `ReasoningSupport::delegates` says a mode is this one |
| the request | `ReasoningSupport::requested` gives that level before a backend is built, so a turn, a `/compact` and a subagent all run at it |
| the instruction | a note in the conversation, by persistent mode's rules |
| how long it lasts | `ThinkingState::lasting`, the level under it |

**Another provider's `ultra` has no `ultra_effort`.** It is a level like the
rest: sent by its name, saved, and on Ctrl+T's cycle.

### What the model is told

codex's words (`src/ultra.rs`), without what isn't so here: it is named the
`agent` tool, and not that a subagent may launch agents, since none can. The
turn after the level was left opens on a line that takes them back.

They are a cell-less note, `Automatic delegation on` and `Automatic delegation
off` in the Ctrl+O transcript, and `src/mode_notes.rs` has the one set of rules
for these and persistent mode's: said ahead of the message that opens a turn,
where the conversation was last told otherwise; gone with an undone message; put
back behind a background summary that took them from a running turn; never read
by a summarizer (`docs/llm/persistent-mode.md` *What the model is told*).

- **Persistent mode stands in for the level**, whose request carries no level at
  all, so turning it on takes the instruction back.
- **The main conversation alone is told.** A subagent starts on its prompt, and
  its session view names the level it runs at, not `ultra`. A fork has the
  lead's conversation, this note in it, and a note of its own that rules agents
  out (`docs/agents/fork-agent.md`).
- **With Tools off** in `/settings` nobody is told: `agent` is withheld with the
  rest, and the level is only a level.

### Choosing it, and how long it lasts

`/effort` offers it. The page and the toast put its cost, in codex's words,
behind the record's own line: `Thinking: ultra — Maximum reasoning with
automatic task delegation · highest usage`. **Ctrl+T passes it by**, and leaves
it for the start of the cycle: many agents spend a plan fast, so it is never one
key press past `max`.

It is the conversation's own, as persistent mode is, and gives way to the level
under it, the last one chosen that was not `ultra`, or else the model's default:

| | level |
| --- | --- |
| `/clear`, `/archive` | the one under it |
| a new session | the one `config.json` keeps, which choosing `ultra` leaves alone |
| `/resume`, `--continue`, `/fork` | `ultra`, from the conversation's `model` record |
| a conversation whose file names no model, taken up from one at `ultra` | the one under it |
| a `/model` pick | the model's default, as after any level |

`App::clear_conversation` steps down to it, and `Session::follow_modes` has the
next backend and the session's record follow.

**An older build** kept `ultra` in `config.json` like any level, though every
request then failed. It reads as the model's default
(`ModelSelection::without_ultra`). What the level is asked for at is learned from
the listing, on the probe that asks about persistent mode
(`ReasoningSupport::owes_codex_modes`). A conversation resumed at `ultra` before
that answer asks for `max` (`responses::accepted`), and is told to delegate from
the next turn on.

## Not built

- **codex's rule for the other levels**, to launch no agent unless asked. Here
  the model decides at every level, by what the `agent` tool says of itself, and
  `ultra` presses it to. Taking the instruction back therefore forbids nothing.
- **Subagents that delegate.** An agent here never launches another.
- **codex's warning** when a session may run many agents at once. This app has no
  such limit to read, so the page and the toast name the cost every time.

## Verified live

Against a signed-in Pro account on 2026-12-31. Seven models listed `ultra`: six
of them with `xhigh` for it, and `gpt-6-sol` with nothing, so `max`.

`gpt-6.3-astra` was asked to audit four small modules, each with one bug planted
in it, and not a word about agents. One run each:

| level | agents | time | tokens | bugs found |
| --- | --- | --- | --- | --- |
| `ultra` | 3, launched together; it took the fourth module itself | 1m 41s | 100k, 29k of them the agents' | 4 of 4 |
| `max` | none | 2m 13s | 82k | 4 of 4 |

## Testing

The record's level is tested in `llm::models`; the request, the cycle, what
lasts and the words in `llm::reasoning`; the files in `llm::settings` and
`llm::model_cache`; the notes over turns, an undone message, a summary and
persistent mode, and the choice itself, in `src/app/tests/ultra.rs`. Phase 227
drives the real binary against a stub of the account's endpoints: a file an
older build left at `ultra`, Ctrl+T passing it by, the page and the toast, each
request's level and notes with nothing already sent ever changing, a subagent
at the level and told nothing of delegating, `/clear`, `/resume` from one
conversation at `ultra` to another, a new session under it, and `--continue`
back at it, while `config.json` never has it.
