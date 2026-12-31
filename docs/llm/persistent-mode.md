# `/persistent` — a turn that keeps going

> The level it stands in for, and Ctrl+T, are `docs/llm/reasoning.md`; the
> speed tiers it sits beside in the palette are `docs/llm/fast-mode.md`; the
> sign-in and wire format it rides on are `docs/providers/chatgpt.md`.

Codex's **persistent mode** is for work that takes hours: the model is told
to own the goal end to end, given a day per turn, and given tools to talk to
the user and to wait without ending the turn. `/persistent` turns it on for
the session, on a ChatGPT model whose record lists it.

```
● The baseline build is up: 41 of 44 checks pass.      a message sent mid-turn

● Sleep(10m)
  ⎿  Running…

⣤⣀⣀⣀ Hatching… (2h 4m · ↓ 88k tokens · esc to interrupt)
──────────────────────────────────────────────
❯
──────────────────────────────────────────────
  ◆ gpt-6.3-astra persistent (chatgpt-codex)
```

- **On**: a `Persistent mode: on — Keep working on long-running tasks` toast,
  the record's own line for the level. The footer shows `persistent` where the
  thinking mode was, and the next request carries it.
- **Off**: `/persistent` again (its row then reads `Turn persistent mode
  off`), Ctrl+T, or a level chosen in `/effort`. The thinking mode under it
  was never touched, so the first Ctrl+T returns to it and the next cycles.
- **Not offered**: a model that doesn't list it has no `/persistent` row, as
  one with no speed tier has no `/fast`.

It works mid-turn, as `/fast` does: the state moves at once and the *next*
turn's backend is rebound.

## What codex does

Read out of `openai/codex` (`codex-rs`):

- **It is a reasoning effort.** The catalog lists `persistent` in a model's
  `supported_reasoning_levels`, and `/persistent` selects it. Turning it off
  restores the effort before it.
- **It is not one on the wire.** The Responses API has no such effort; codex
  sends `reasoning.effort: "disabled"`. The model still reasons.
- **Nothing in the harness loops.** The model keeps a turn going because of
  what it is told and because its tools let it talk and wait without ending
  the turn. A final answer ends the turn as ever.
- **The record carries the words.** `model_messages.persistent_instructions`
  is injected as a `<persistent_mode>` message when the mode comes on, and a
  message withdraws it when it goes. `model_messages.persistent_turn_budget`
  gives a turn's length, the sentence naming its deadline, and how often a
  running turn's deadline moves on.
- **It is the session's.** The effort is never saved as a default.
- **Subagents run without it.**

## What we build

`llm::persistent` is the pure core, a sibling of `llm::service_tier` rather
than one more `ReasoningEffort`: the mode replaces the level instead of being
a stop past the highest, so it is no rung of Ctrl+T's cycle or `/effort`'s
slider, and the level under it survives.

| | speed tier | persistent mode |
| --- | --- | --- |
| detected from | the record's `service_tiers` | the record's `persistent` level and `model_messages` |
| pure state | `SpeedState` on `App::speed` | `PersistentState` on `App::persistent` |
| switched by | each tier's command (`Action::SetSpeed`) | `/persistent` (`Action::SetPersistent`) |
| rides the request as | `service_tier` | `reasoning.effort: "disabled"`, three tools, and notes in the conversation |
| shown | after the thinking mode | in the thinking mode's place |
| kept | in `config.json`, for the directory | the offer in `config.json`; that it is on, only in the rollout |

### Detection

`PersistentSupport::of_record` reads a `/models` record: `Some` only when its
levels list `persistent`. Several records carry the instructions without
listing the level, and offer nothing. A model that lists it with no
instructions gets the app's own, `prompts/persistent_mode.md`; a budget that
doesn't parse is left out and costs the mode nothing.

The catalog lists the level only to a client version that knows it, which the
version this app sends does (`docs/providers/chatgpt.md`). A `/model` pick
seeds the state from the picked entry, and the startup capability probe fires
once for a saved ChatGPT selection from before the mode was known.
`ModelSession::persistent_known` keeps *unknown* apart from *not offered*, the
speed tiers' rule. The model cache's version is 2 because of it: an older file
says nothing about the mode, and must not be read as saying there is none
(`docs/llm/model-cache.md`).

### The request

`ModelConfig::persistent` is a `PersistentRun` while the mode is on. Its being
there is what `llm::responses` reads to send
`reasoning: {"effort": "disabled", "summary": "auto"}` over whatever level the
session has, and what `LlmBackend` reads to offer the tools. It is put on in
`ModelSession::rebuild` alone, so no request beside the session's has it: the
`/compact` summary runs at the level under it, and the classifier, title,
recap and prompt suggestion clear it as they clear the tier.

### What the model is told

Two notes, recorded in the history as cell-less `HookNote`s (nothing on
screen; Ctrl+D shows them) ahead of the message that opens the turn:

- **`Persistent mode`** — the instructions, once; their withdrawal, in
  codex's words, at the first turn after the mode went off; a replacement when
  a switch brought different ones.
- **`Persistent deadline`** — the time and the turn's deadline, at each turn's
  start. The first carries the budget's instructions; the ones after it only
  the new time.

What is owed is **derived** (`notes_owed`) from the notes the conversation
still holds, never tracked. A resume, a fork, a rewind past the toggle and a
compaction each leave a context, and what is in it is what the model knows.
They sit ahead of the user's message so that stays the last thing the model
reads, and so an Esc that undoes the turn takes back the message alone.

A compaction drops the notes with everything else, so `restate_persistent`
puts back the ones in force right after the marker, as a goal's state is
(`docs/slash-commands/goal.md`): the instructions, and with a turn still
running its deadline. The summarizer never reads them, so a summary can't
outlive the mode with its rules inside. A turn that outlives the budget's
refresh interval (12 hours) is given a new deadline at its next round, through
the seam a goal's edit takes (`PendingInput::Deadline`).

The record's text is fitted to this app before the model reads it: codex's
`clock.sleep`, `clock.curr_time` and `send_user_message_async` become the
names below, since a wire function's name holds no dot, and a paragraph about
a tool only codex's desktop app has is left out.

### The tools

Offered to the main agent while the mode is on (`llm::persistent_tools`),
through no permission prompt, since none of them touches anything:

- **`send_message_to_user_async`** `{message}` — a message that leaves the
  turn open. It is something the agent said, so it is drawn as a reply rather
  than as a tool cell, whole, in the conversation and in Ctrl+O.
- **`sleep`** `{duration_ms}` — up to 12 hours. It ends early for a message
  the user typed, for anything that finished in the background, and for Esc.
  It waits on a bell those ring (`crate::wake`), so an app asleep for hours
  wakes no thread (`docs/performance/idle-cpu.md`). It takes nothing off
  either queue: the round boundary delivers what woke it, as after any tool.
- **`current_time`** — the time in UTC.

None of the three is progress on a goal (`docs/slash-commands/goal.md`), and
neither the clock nor a sleep is an action the auto-mode classifier reads
about.

A subagent started fresh runs at the level under the mode, without the tools.
A **fork** keeps the lead's request byte for byte, which its prompt cache
depends on (`docs/agents/agent-context-gauge.md`), so its request still lists
the tools and a call to one is refused with the reason.

### How long it lasts

The mode is a choice about *this* work, so it ends with the conversation:

| | |
| --- | --- |
| a new session in the directory | off: `config.json` keeps the offer, never that it was on |
| `/resume`, `--continue`, `/fork` | as the conversation had it, from its `model` record (`docs/sessions/session-model.md`) |
| a resume onto a model the environment pins | off, as the pin outranks the record |
| `/clear`, `/archive` | off |
| a `/model` pick | off, the same model included |
| `alter-zero -p --continue` | off: nobody is at it, and a run ends when its turn does |

## Not built

- **Codex's model picker.** On a model without the mode its `/persistent`
  offers the ones that have it. Here the row isn't listed, `/fast`'s rule.
- **Codex's reminders of the time** before each request. The deadline note
  names the time at each turn's start and `current_time` answers after that.
- **An elapsed clock in the footer.** The status line already times the turn.

`/goal` is separate and composes with it. A goal starts another turn when one
ends; the mode keeps one turn from ending.

## Verified live

Against a signed-in ChatGPT account on 2026-12-31: `gpt-6.3-astra` alone
listed the level, with instructions and a day's budget renewed every 12 hours,
and only to a client version past 0.177.0. `reasoning.effort` answers 400 to
`persistent`, and 200 to `disabled`, which reasoned (44 tokens on a small
puzzle) with a summary asked for. Told of the mode in a user message, as every
note here is, the model answered a question through
`send_message_to_user_async` and went on with the turn, as it did when told in
a developer message. The app itself, driven in tmux, started a command in the
background, said so and went on, slept, was woken by the command finishing and
reported its output; a message typed three seconds into a ten-minute sleep ended
it and was answered in the same turn.

## Testing

The parse, the wording, what is owed in each state, and the renewed deadline
are `llm::persistent::tests`; the tools and what wakes a sleep
`llm::persistent_tools::tests`; the wire effort `llm::responses::tests`; what
the lead, a fork and a fresh agent are offered `llm::backend::tests`; the
command, the ways out, and the notes across undo and compaction
`src/app/tests/persistent.rs`. Phase 222 drives the binary against a stub and
reads both the screen and the requests.

`live_chatgpt_persistent_mode_is_listed_and_its_effort_is_served`
(`tests/live_caching.rs`, ignored) checks the listing and the wire effort
against a real account.
