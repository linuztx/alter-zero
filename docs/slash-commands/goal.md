# /goal — keep working toward one objective across turns

`/goal <objective>` gives the session a **goal**: one objective the agent
keeps working on, turn after turn, without being asked again, until it is
achieved, the user pauses or clears it, or the agent reports that it is
stuck. It is a port of openai/codex's `/goal` (its *traditional* mode; the
persistent mode is not ported).

```
● Goal set: make every smoke phase pass on macOS

● Ran 3 shell commands (ctrl+o to expand)
● Two phases still fail: 079 and 153. Looking at 079 first.
⣤⣀⣀⣀ Hatching… (2m 4s · ↓ 18.2k tokens · esc to interrupt)
──────────────────────────────────────────────────────────────────────
❯
──────────────────────────────────────────────────────────────────────
  ◆ gpt-5.5 high · Pursuing goal (6m 12s)        ▰▰▱▱▱▱▱▱ 61k/300k (20%)
  ▸ ~/src/alter-zero ⎇ main                                      ⏵⏵ auto
```

## What codex does (findings)

From openai/codex (`codex-rs/tui/src/goal_display.rs`,
`chatwidget/slash_dispatch.rs`, `chatwidget/goal_menu.rs`,
`bottom_pane/chat_composer/slash_argument.rs`, `ext/goal/`,
`tools/src/goal_spec.rs`):

- **The command.** `/goal` shows the goal; `/goal clear|edit|pause|resume`
  (the whole argument, case-insensitive) runs that control; anything else
  is a new objective. `/goal edit` opens a one-field editor over the
  objective. A new objective over an unfinished goal asks `Replace goal?`
  first; a complete goal is replaced without asking.
- **The argument list.** Typing `/goal ` lists `clear`, `edit`, `pause`,
  `resume`, filtered by the word typed and hidden when none matches; Tab
  inserts the highlighted word, Enter submits the draft as typed.
- **Statuses.** active, paused, blocked (shown *stalled*), usage-limited,
  budget-limited, complete. Only an active goal continues.
- **Continuation.** Whenever the thread goes idle after a turn that
  finished normally and the goal is active, the runtime starts a turn on
  its own, whose input is a hidden steering message (`continuation.md`:
  persist across turns, work from evidence, the no-progress check, the
  completion and blocked audits). Setting or resuming a goal on an idle
  thread starts one at once. Queued user input goes first.
- **Stops.** The model's `update_goal` (complete, blocked, or paused at the
  user's request); the user's pause or clear; Esc on a goal turn (the TUI
  pauses the goal); a turn error (blocked); three automatic turns with no
  activity (blocked); the token budget (budget-limited).
- **Tools.** `get_goal`, `create_goal` (only when asked, only when no goal
  is unfinished, optional `token_budget`) and `update_goal`
  (`complete|blocked|paused`), offered on every step.
- **Display.** A footer label: `Pursuing goal (12m)`, `Goal paused (/goal
  resume)`, `Goal stalled (/goal resume)`, `Goal unmet (…)`, `Goal achieved
  (…)`.
- **Listing.** A thread with no user message yet takes its goal's objective
  as its preview, so a thread a goal started is listed and resumable.

## What we build

### The command (src/goal.rs, src/app/goal.rs, src/app/commands.rs)

`/goal` is `CommandEffect::Goal`, described as `Set or view the goal for a
long-running task` (codex's words, capitalised), listed **after `/usage`**.
No other command starts with `g`. It is the first command that **takes an
argument**, so the draft `/goal …` never reaches the model as a message:
Enter parses it (`goal::parse_goal_command`) ahead of the steer, queue and
agent-view routes, mid-turn too, as codex's `available_during_task` does.
The draft is kept for ↑ like a sent message.

| typed | does |
| --- | --- |
| `/goal` | commits the goal's summary as a notice, or toasts `No goal is set — /goal <objective> to set one` |
| `/goal <objective>` | sets the goal and, when idle, starts a goal turn at once; over an unfinished goal it asks first (*Replace goal?*) |
| `/goal clear` | clears the goal |
| `/goal edit` | opens the *Edit goal* page |
| `/goal pause` | pauses an active goal: no further goal turns |
| `/goal resume` | makes a paused, stalled or achieved goal active again and, when idle, starts a goal turn |

A control is recognised only when it is the **whole** argument,
case-insensitive (`/goal Pause`), so `/goal pause the build first` is an
objective, as in codex. The objective is trimmed; an empty one is no
objective, and one longer than `goal::MAX_OBJECTIVE_CHARS` (4,000, codex's
limit) is refused with a toast.

Every change the user makes is said where it happened, as a `●` system
notice: `Goal set: {objective}`, `Goal updated: {objective}`, `Goal paused`,
`Goal resumed`, `Goal cleared`. The model reads each as a `[system]` note
(`docs/context/context.md`) — the evidence codex records as its hidden
`user_goal` messages, that the user and not the model changed the goal.
Mid-turn, the notice lands at the frontier the way every notice does: the
streaming reply is flushed first, so it can split a sentence. `/goal` alone
commits the summary codex shows, as a notice the model reads too:

```
● Goal
  Status: active
  Objective: make every smoke phase pass on macOS
  Time used: 6m 12s
  Tokens used: 61k
  Token budget: 200k

  Commands: /goal edit, /goal pause, /goal clear
```

The budget row shows only when the goal has one; the commands follow the
status, as codex's do.

A refusal is a toast and changes nothing: `No goal is set — /goal
<objective> to set one`, `No goal to clear`, `Can't pause the goal: it is
complete` (`it is already paused` when it is), `Can't resume the goal: it
used its token budget`, `Can't set the goal: the objective is over 4000
characters`, `/goal is unavailable in an agent's view`.

### The `/goal ` list (src/app/goal.rs, src/ui/menu.rs)

Typing a space after `/goal` turns the palette into the goal's own list —
the palette's second list, on the same band, so every rule that opens,
closes and displaces the palette holds for it:

```
❯ /goal 
──────────────────────────────────────────────────────────────────────
  clear                    Clear the goal
  edit                     Edit the goal's objective
  pause                    Pause work toward the goal
  resume                   Resume work toward the goal
```

- It lists codex's four controls in codex's order, each with a short
  description (codex's list has none), and **filters by the word typed**
  (`/goal p` leaves `pause`). A word no control starts with hides it: the
  user is typing an objective. It shows only while the draft is `/goal`, a
  space and at most one word on the first line.
- It has no `(n/total)` counter: four rows always fit. When the band is too
  narrow for a description beside its name, every description goes, never
  just one, so the column holds still (`menu::goal_list_lines`).
- **It opens with no row highlighted.** Codex highlights `clear` but sends
  the draft as typed on Enter; here the highlight is what Enter acts on, so
  nothing is highlighted until the user picks a row — ↑/↓ moves onto the
  list, and a typed letter highlights the first row it matches. Enter with
  no row highlighted runs the draft as typed (`/goal ` shows the goal),
  so a bare Enter never clears it.
- Enter on a highlighted row runs that control (`/goal pa` + Enter pauses;
  codex would set the objective `pa`). Tab completes the highlighted word,
  or the first one, into the draft (`/goal pause`) and runs nothing, as in
  codex.
- Esc hides the list for the draft as it stands; the next edit shows it
  again (codex's dismissal rule).
- In the palette, Tab on `/goal` completes `/goal ` and opens this list
  (codex's `selected_command_completion`), where it runs every other
  command; Enter on `/goal` shows the goal.

### The pages (src/app/goal.rs, src/ui/goal_view.rs)

**Replace goal?** — a confirmation, `/archive`'s sibling. The title is the
question; the dim line under it is the new objective (`New objective: …`,
cut on a `…` past 200 columns); the answers are `1. Cancel` (first and
highlighted, the safe answer) and `2. Replace current goal`; the
highlighted one's description sits under the list (`Keep the current
goal.`, `Set the new objective and start it now.`); the hint is
`/archive`'s. ↑/↓ move, a digit picks, Enter acts, Esc closes as Cancel
does. Replacing resets the goal's accounting and starts the new one as a
set does.

**Edit goal** — a form, `/secrets`' sibling: the title, a dim line
(`Saving keeps the time and tokens spent so far. An achieved goal starts
again.`), the objective in one field behind `❯` (prefilled, wrapped up to
eight rows, the caret at its end, `Type a goal objective and press Enter`
when empty), and the hint `enter save  shift+enter newline  esc back`.
Enter saves a non-empty objective; Shift+Enter or Alt+Enter breaks a line;
Esc goes back without a change; a paste lands in the field. An edit keeps
the status and the accounting, except that a budget-limited or complete
goal becomes active again (codex's `edited_goal_status`). Saving while a
goal turn runs reaches the model through the notice at the frontier.

Both pages own every key while open (`App::on_key_goal_page`, routed ahead
of the composer); Ctrl+C closes either without a change. Dropping the goal
(`/clear`, `/archive`) or restoring one (a resume) closes them too, so a
page never outlives the goal it was opened over.

### Statuses (src/goal.rs)

| status | label | how it gets there | continues |
| --- | --- | --- | --- |
| `active` | active | set, replaced, edited (from budget-limited or complete), resumed | yes |
| `paused` | paused | `/goal pause`, Esc on a turn, the model's `update_goal` at the user's request, a session reopened with an active goal | no |
| `blocked` | stalled | the model's `update_goal`; a turn that fails; three goal turns in a row without a tool call | no |
| `budget_limited` | limited by budget | the tokens used reach the goal's token budget | no |
| `complete` | complete | the model's `update_goal` | no |

Codex's usage-limited status is not ported: a provider's usage limit ends
the turn as an error, and an error stalls the goal.

### Goal turns (src/tui/turn.rs, src/app/goal.rs)

A **goal turn** is a turn the loop starts on its own, like the follow-up
turn for a background completion (`docs/tools/background.md`): no user
message, a cell-less `HookNote` (label `Goal`) at the frontier carrying the
**continuation note** (`prompts/goal_continuation.md`: codex's
`continuation.md`, Apache-2.0, adapted — wrapped in `<goal_context>`, the
objective inline between `<objective>` tags as data rather than
instructions, the tokens used, the budget and what is left of it, and no
`update_plan` paragraph, a tool this app has not). Ctrl+O shows the note;
the model reads it as a user message, and every later request replays it in
place. No `UserPromptSubmit` hook fires for it (a loop-initiated turn).

- **When.** At every turn end (`Session::dispatch_after_turn`) after a turn
  that **finished normally**, while the goal is active: a queued user batch
  goes first, then the background follow-up, then the goal — a goal turn
  owed behind either is owed again when that turn ends. Setting or resuming
  a goal while idle starts one at once. An interrupted or failed turn never
  continues on its own.
- **Esc** on any turn while the goal is active pauses it (`Goal paused`
  under the interrupt notice and the turn's summary), so the next message
  the user sends is not followed by goal work they did not ask for. A goal
  turn holds no user message, so Esc keeps what it did rather than undoing
  a submission (`docs/input/interrupt.md`).
- **Breakers.** A turn that fails stalls an active goal. Three goal turns in
  a row that made no tool call stall it too (codex's no-activity breaker,
  counted on tool calls: a turn that only talks moves no work). The budget
  stops it.

### The model's tools (src/llm/goal.rs, src/llm/tools.rs)

`get_goal`, `create_goal` and `update_goal`, codex's names and contract,
their descriptions shortened (`AGENTS.md`'s schema-prose rule). They are on
the main session's backend only — not a subagent's, not a `-p` run's, and a
fork is refused (`docs/agents/fork-agent.md`) — always loaded (never
deferred, `docs/tools/tool-search.md`), and need no permission. Their cells
are `● GetGoal`, `● CreateGoal(objective)` and `● UpdateGoal(status)` over
how the goal stands after the call (`Goal complete`, `Goal active: …` for
`get_goal`, `No goal is set`); the model reads the goal as JSON instead
(`ToolOutcome::context`, the `ask` tool's split). A refusal is one red text
both read.

- `get_goal` returns the goal as JSON: objective, status, tokens and time
  used, the budget and what is left of it.
- `create_goal` sets a new active goal (optional `token_budget`) only when
  there is none or it is complete; otherwise it fails, telling the model to
  finish the existing goal first.
- `update_goal` sets `complete`, `blocked` or `paused`; never `active`. A
  budget-limited goal stays budget-limited unless it is completed. A
  completion that spent time or a budget asks the model to report the
  final usage (codex's `completionBudgetReport`).

**One goal, two holders.** The tools run on the tool thread against the
shared `goal::GoalRegistry` while the loop's copy is `App::goal`, the
`TaskRegistry` pattern (`docs/tools/task-tools.md`). The loop adopts the
registry's goal when a goal call's cell resolves (`App::adopt_goal`), and
writes its own over the registry only where its copy is the newer one:
after every change the user makes (the user's word wins over a call still
in flight), on each usage frame (it reaches the loop before that round's
tools run, and carries the tokens just counted), at every turn end, and
right after an adoption. Writing it on every loop iteration would overwrite
a call's change before the loop had read it.

### Accounting

A goal counts what is spent while it is active or budget-limited: each
usage frame adds its uncached input and its output (codex's metric), and
each turn's elapsed time is added when the turn ends. Reaching the token
budget marks the goal budget-limited; the turn runs to its end and no goal
turn follows.

### The footer (src/ui/footer.rs)

The model row carries the goal after the shells, as codex's footer does:

| status | label | colour |
| --- | --- | --- |
| active | `Pursuing goal (6m 12s)`, or `Pursuing goal (12.5k / 80k)` with a budget | dim |
| paused | `Goal paused (/goal resume)` | dim |
| blocked | `Goal stalled (/goal resume)` | warning |
| budget-limited | `Goal unmet (80k / 80k tokens)` | warning |
| complete | `Goal achieved (6m 12s)`, or `(80k tokens)` with a budget | success |

The time is the goal's own, live while a turn runs. Too narrow, the label is
the first thing the row cuts. An agent's view leaves it out: the goal is the
main conversation's.

### Saving (src/session.rs, src/tui/recorder.rs)

The rollout keeps the goal as a newest-wins `goal` record
(`docs/sessions/rollout-records.md`), written whenever the goal changes —
`{"goal":null}` once it is cleared — and again on a rewrite, so `/resume`
and `--continue` bring it back. A goal that was active comes back
**paused**: reopening a session never spends tokens on its own.

`/clear` and `/archive` drop the goal. `/fork` and a backtrack keep it as it
is; the `/resume` picker's fork (`f`) and carrying the conversation into a
worktree keep it too, paused if it was active, as a resume does.

A conversation `/goal` started holds no message of the user's, only the
notice and the goal turn's note, so it takes the objective of its first goal
turn as its preview (`session::preview_of`, `goal::note_objective`) —
codex's rule. It lists in `/resume`, continues with `--continue`, and
counts as said for `/archive`, `/fork` and `/worktree`. Its title, which is
built from the user's messages, waits for the first one.

### The offline demo (src/stream/dummy/goal.rs)

A prompt that opens with the continuation note's `<goal_context>` tag plays
the `goal` scenario, first in the registry since the note carries the
user's objective, which can name any other demo's cue
(`docs/testing/dummy-backend.md`). It says it is checking the state, reads
`about.py`, says the audit passed and calls `update_goal` with `complete`
through the real executor on the session's registry, so `/goal <anything>`
runs one goal turn offline and leaves `Goal achieved` in the footer. A goal
cleared while it runs makes the call fail red, and the reply says so; a turn
cancelled before the call never makes it.

## Known divergences from codex

- The list opens with no row highlighted, Enter on a highlighted row runs
  it, and its rows carry descriptions (see above).
- The summary is a `●` notice the model also reads, not a TUI-only cell.
- `Replace goal?` lists the safe answer first, as `Cancel` (this app's
  confirmation rule; codex lists Replace first).
- No usage-limited status, no persistent mode, no spilling of long
  objectives to a file (the 4,000-character limit is enforced instead), no
  `Resume paused goal?` prompt after `/resume` (the footer says
  `/goal resume`), no `/gooal` aliases.
- The no-activity breaker counts turns without a tool call, not turns
  without any output.
- Codex drops the goal on an ordinary fork; `/fork` keeps it, as it keeps
  the task list.

## Testing

`src/goal.rs` pins the grammar, the transitions, the note and the tool
results; `src/app/tests/goal.rs` the list, the keys, the pages and the turn
bookkeeping; `src/ui/tests/goal.rs` the list's rows, the pages' frames and
the footer label; `src/llm/goal.rs` and `src/llm/tools.rs` the tools;
`src/session.rs` and `src/tui/recorder.rs` the record and the preview;
`src/stream/tests/goal.rs` the offline demo; and
`scripts/smoke/phases/193-goal.sh` the whole flow in the offline demo: the
list, a goal turn to `Goal achieved`, Esc's pause, the edit and replace
pages, the clear, and a conversation reopened with its goal paused.
