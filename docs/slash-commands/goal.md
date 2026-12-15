# `/goal` — a long-running objective the agent keeps working toward

Date: 2026-12-15

## Goal

Codex CLI's `/goal`, ported: the user gives the session one **objective**,
and the agent keeps working toward it turn after turn, on its own, until the
objective is achieved, the user pauses or clears it, or a guard stops it. One
goal per conversation. While it is active, every turn that ends with the
composer idle starts the next **continuation turn**, which tells the model to
keep going, to verify its work against the objective, and to mark the goal
complete only when the evidence proves it.

The command takes arguments, the one slash command that does:

| Typed | Does |
| --- | --- |
| `/goal` | commits a summary of the goal: status, objective, time and tokens used, and the commands that apply |
| `/goal <objective>` | sets the objective and starts working on it; over an unfinished goal it asks first (*Replacing a goal*) |
| `/goal clear` | removes the goal at once |
| `/goal edit` | opens the objective in a one-field form (*Editing a goal*) |
| `/goal pause` | stops continuation turns; a running turn finishes |
| `/goal resume` | makes the goal active again, starting a turn at once when idle |

A control word counts only when it is the **whole** argument, case
ignored: `/goal PAUSE` pauses, `/goal pause the build` sets that objective.
Everything else after `/goal ` is the objective, newlines included, trimmed.
`/goal` works mid-turn; none of its forms interrupts the turn.

## The argument band

Typing `/goal ` — the command, a space — opens a band under the box offering
the four control words, the `$` skill band's shape (`ui::menu`):

```
─────────────────────────────────────────────────────
❯ /goal pa
─────────────────────────────────────────────────────
→ pause   Stop starting turns for the goal
  (1/1)
```

- **What it shows**: `clear`, `edit`, `pause`, `resume`, always in that
  order and whatever the goal's state — codex's `GOAL_CONTROLS`, static
  and state-blind — each beside a dim description. The words are filtered
  by the text from the token's start to the caret, a case-ignoring prefix
  (`/goal r` offers `resume`), and the band closes when nothing matches,
  so typing an objective (`/goal improve…`) is never covered.
- **When it shows**: only while the caret is inside the **first** argument
  word, on the first line, so `/goal pause ` (a space after) shows nothing.
- **Keys**: **Tab** accepts — it replaces the whole first word with the
  highlighted one, puts the caret after it with no trailing space, and the
  band stays closed for that text. **Enter never accepts**: it submits the
  draft as typed, so `/goal pa` + Enter sets the objective `pa` (codex's
  rule). ↑/↓ move and wrap; Esc closes the band and it stays closed until
  the text changes. Any other key edits the draft and the band refilters.
- **From the palette**: Tab on the `/goal` row completes the draft to
  `/goal `, opening the band; Enter on it runs bare `/goal`. Tab on every
  other row still runs it.

The state is `App::goal_band` (`src/app/goal.rs`), refreshed at the same
edit sites as the `$` band; the rows are `ui::goal_band_lines`, counted by
`ui::goal_band_rows` in `ui::band_rows` with the other bands, so the box
never moves.

## What the user sees

**A notice for every change the user makes**, a `Role::System` cell that the
model also reads as `[system] …`, which is how it learns the user set,
paused, resumed or cleared its goal (codex records the same facts as hidden
`user_goal` context):

```
● Goal active · "Add retries to the upload client"
● Goal paused · "Add retries to the upload client" · 4m 10s
● Goal cleared
```

The time follows only once some was spent, and `{used}/{budget} tokens` only
when the goal has a budget. A change the system makes — a guard stopping the
goal, the budget running out — commits nothing: the strip says it, as
codex's footer does. Asking for what can't be done is a toast that names
why: `No goal to clear`, `Can't pause: no goal is set`.

**Bare `/goal`** commits the summary (codex prints the same facts as a plain
block):

```
● Goal active · "Add retries to the upload client"
  Time used: 4m 10s · Tokens used: 38.2k · Token budget: 80k
  Commands: /goal edit, /goal pause, /goal clear
```

With no goal it is the toast `No goal is set — /goal <objective> starts
one`.

**The strip carries the state.** While a turn runs, one dim row hangs off the
status line, the compaction row's sibling (`src/ui/goal_row.rs`, counted in
`ui::hang_rows`); at rest the same words sit above the box, the idle task
block's sibling, for every status but complete. An agent's session view
shows the agent, so it has none:

```
⣤⣀⣀⣀ Hatching… (2m 3s · ↓ 3.1k tokens · esc to interrupt)
  ⎿  Pursuing goal (6m 13s)
```

| Status | Label | Row |
| --- | --- | --- |
| active | `active` | `Pursuing goal (6m 13s)`, or `Pursuing goal (38.2k / 80k)` with a budget |
| paused | `paused` | `Goal paused (/goal resume)` |
| blocked | `stalled` | `Goal stalled (/goal resume)` |
| budget limited | `limited by budget` | `Goal unmet (81.4k / 80k tokens)`; `Goal abandoned` with no budget |
| complete | `complete` | `Goal achieved (6m 13s)`, or `Goal achieved (38.2k tokens)` with a budget; in a turn only |

The active row's clock ticks with the status line's, the goal's banked time
plus the running turn's (`App::goal_time_used`); without a budget it is
always shown, from `0s`. The labels and rows are codex's footer and summary
words; durations and tokens use the app's formatters (`format_elapsed`,
`format_token_count`).

## Replacing a goal

`/goal <objective>` over a goal that is not complete opens a confirmation,
the `/archive` page's shape (`ui::goal_view`, `GoalPage::Replace`):

```
─────────────────────────────────────────────────────
  Replace goal?
  New objective: "Port the parser to the new API"

  ❯ 1. Keep current goal
    2. Replace goal

  Keep the current goal, "Add retries to the upload client", and its usage
  so far.

  ↑↓ navigate  enter select  esc close
─────────────────────────────────────────────────────
```

The safe answer is first and highlighted, so Enter straight away changes
nothing (codex lists `Replace current goal` first; the confirmation family's
rule wins here). The line under the answers describes the highlighted one;
Replace's reads `Set the new objective and start it now, from zero usage.`
A complete goal is replaced without asking: finished work has nothing to
lose.

## Editing a goal

`/goal edit` opens the objective in a one-field form (`GoalPage::Edit`):

```
─────────────────────────────────────────────────────
  Edit goal
  Saving keeps the goal's status and its usage so far.

  ❯ Add retries to the upload client, with backoff

  enter save  esc close
─────────────────────────────────────────────────────
```

Enter saves the trimmed text (a blank field is refused with a toast);
Alt+Enter or Shift+Enter breaks a line; a paste lands in the field. Saving
keeps the status and the usage, except that a goal limited by budget or
complete becomes active again, as codex's `edited_goal_status` does — and
the blurb says so: `Saving makes the goal active again, keeping its usage
so far.` The form is `/secrets`' (`model_view::framed_page`), its field
`model_view::text_field_rows`.

## What the model gets

Three tools, offered with the task tools on the main session's backend
(`LlmBackend::with_goals`), never to a subagent (a fork, offered the lead's
set, is refused) and never in a headless run (`-p`), which has no goal to
pursue: it ends with its one turn. Codex's `get_goal`, `create_goal` and
`update_goal`, spelled the way alter-zero spells tools:

- `getgoal` — no parameters; the goal and how much budget is left.
- `creategoal` — `objective` (required) and `token_budget` (optional,
  positive). Only on the user's explicit request; it fails while an
  unfinished goal exists.
- `updategoal` — `status`: `complete`, `blocked` or `paused`. The model
  can't resume a goal or limit it; those are the user's and the system's.

Each answers the model with codex's compact JSON, `{"goal":{…},
"remainingTokens":…,"completionBudgetReport":…}`, and codex's error strings
(`cannot create a new goal because this thread has an unfinished goal;
complete the existing goal first`), while the cell shows words:
`● UpdateGoal(complete)` over `⎿ Goal complete`. The descriptions are
codex's, cut to what every request can afford (AGENTS.md *Tool schema
prose*); the audit rules live in the continuation prompt, which only a goal
turn carries.

The tools run against `goal::GoalRegistry`, a mirror of the goal the
boundary keeps in step with `App` after every change (`Session::sync_goal`):
replaced whole between turns and for a change the user made, while mid-turn
only what the loop alone keeps — the usage, the budget's limit — is handed
over (`GoalRegistry::sync_usage`), so a sync never undoes a call whose event
is still on its way. What a call changes
comes back as `StreamEvent::GoalUpdated` — the new goal, or just the new
status — and `App` applies it to its own copy, the one the user's commands
also change, so a usage charge and a model call can never undo each other.

## Continuation turns

`Session::dispatch_after_turn`, every turn's end, starts the next turn in a
fixed order: a queued message first, then a background completion the model
hasn't heard of, then, with neither, the goal's continuation
(`Session::start_goal_turn`). Setting or resuming a goal while idle starts
one at once. A continuation needs an active goal and a conversation this
process owns.

The turn has no user message. Its cause is a cell-less `HookNote`
(`App::record_goal_continuation`) holding `prompts/goal_continuation.md`
with the objective and the budget filled in — codex's `continuation.md`,
its objective inline rather than a separate context entry, and its
`update_plan` advice turned into the task tools'. Ctrl+O shows it under
`Goal`; the model reads it verbatim, so a resumed conversation replays it.
The objective goes into the prompt last, escaped, so nothing in it is read
as a placeholder, and `goal::continuation_objective` reads it back out.

The offline demo answers a continuation as a model that finishes at once
would: its `goal` scenario, chosen by the prompt's first line, calls
`updategoal` with `complete` through the real executor, so the cell, the
JSON and the change it applies are the live loop's
(`docs/testing/dummy-backend.md`).

What stops the loop, each moving the goal off `active`:

- **Esc** (or Ctrl+C) interrupting a turn while the goal is active pauses it,
  with the `Goal paused` notice — codex's TUI does the same.
- **A turn that fails** (the backend's error) leaves the goal `blocked`.
- **Three empty continuation turns in a row** — no reply text, no thought,
  no tool call — leave it `blocked`. A turn with any of those, a turn the
  user started, or any change the user makes resets the count.
- **The budget**: a goal with a `token_budget` turns `budget limited` once
  its tokens reach it.
- **The model** marks it `complete`, `blocked` or `paused`.

## Usage accounting

A turn is charged to the goal when it starts with the goal active or
budget limited, the user's turns as much as continuations; a goal set or
resumed mid-turn adopts the running turn from that moment.

- **Tokens** are charged per round, as each usage frame arrives
  (`App::apply_usage`): the input the provider didn't serve from cache, plus
  the output — codex's `input − cached + output`. A backend that reports no
  usage (the offline demo) charges none.
- **Time** is the turn's wall-clock seconds, charged when it ends.
- When the model changes the status, or the user pauses or clears, what the
  turn has spent so far is charged first and the rest of the turn is not.

Codex also steers a wrap-up message into the turn that crosses the budget,
and an edit's new objective into a running turn; here the crossing turn runs
to its end and no continuation follows it, and an edit reaches the model in
the next continuation prompt.

## Persistence

The goal is part of the conversation's rollout: a `goal` sidecar line
(`session::goal_line`) carries the whole goal, or `null` once cleared,
each time it changes, after the items that changed it; the newest wins, as
the `model` and `thread_title` lines' does (`docs/sessions/resume.md`).
Resuming the conversation restores it, an active goal as **paused** so
that a resume never spends
tokens the user didn't ask for; the strip says `Goal paused (/goal resume)`.
`/clear` and `/fork` start without a goal (codex's fork carries none by
default); `/worktree` carries it on, paused, as a resume brings it back.

A conversation `/goal` began has no message of the user's, yet it lists in
`/resume`, and `--continue` finds it: its preview is the objective its first
continuation carried, whichever of that and the user's first message came
first (codex previews such a thread by its objective;
`session::preview_of`, `docs/sessions/resume.md`). The preview is read from
the continuation's note rather than from a `goal` line because the note is
history: it keeps its place through a rewrite, a fork and a `/worktree`
carry, which write the goal's line last or not at all. `/fork`, `/archive`
and `/worktree` take such a conversation on the same rule.

## Codex, and where this differs

| Codex | Here |
| --- | --- |
| Goals live in SQLite, apart from the rollout | the rollout's `goal` lines |
| `usage_limited` for an account's usage limit | folded into `blocked`: any failed turn |
| `get_goal`, `create_goal`, `update_goal` in a `goals` namespace | `getgoal`, `creategoal`, `updategoal`, the house spelling |
| the objective as a `goal_objective` context entry | inline in each continuation prompt |
| budget and edit steering into the running turn | the next continuation prompt says it |
| a `Replace goal?` page with the replace answer first | the safe answer first |
| the goal in the footer's hint row, kept after completion | a strip row, gone at rest once complete |
| an oversized objective saved to a file | refused past 4,000 characters |

## Code

- `src/goal.rs` — the goal, its statuses and transitions, the three tools,
  the registry, the continuation prompt's rendering and reading.
- `src/app/goal.rs` — the band, the commands, the notices, the pages' keys,
  the accounting and the guards.
- `src/ui/menu.rs` — the band's rows (`goal_band_lines`, `goal_band_rows`);
  `src/ui/goal_view.rs` — the replace and edit pages; `src/ui/goal_row.rs`
  — the strip row.
- `src/llm/goal.rs` — the tools' executor.
- `src/tui/goal.rs` — continuation turns, the registry's sync and the
  rollout.
- `src/session.rs` — the `goal` record and the preview a goal gives.
- `src/stream/dummy/turns.rs` — the offline demo's `goal` scenario.
- `prompts/goal_continuation.md` — the continuation prompt.
- Tests: `src/goal.rs`'s own, `src/app/tests/goal.rs`,
  `src/ui/tests/goal_view.rs`, `src/ui/tests/goal_row.rs`, the band's in
  `src/ui/tests/menu.rs`; smoke phase `193-goal`.
