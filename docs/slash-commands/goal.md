# `/goal` — keep working toward an objective across turns

`/goal <objective>` hands the agent an objective and keeps it working, turn
after turn, until the objective is met, the agent says it cannot go on, the
turn budget runs out, or you stop it. One ordinary turn ends when the model
stops calling tools; a goal starts the next turn for it.

```
● Goal set: make cargo test pass on this branch

Ran 1 shell command (ctrl+o to expand)
…
↻ Continuing toward the goal (turn 2/20)

● UpdateGoal(complete)
  ⎿  The goal is marked complete. No more goal turns will start.
…
✔ Goal achieved in 2 turns
```

The offline demo plays exactly this (`docs/testing/dummy-backend.md`):
`/goal` with any objective runs one turn of work, continues once, and reports
the goal met.

## Commands

| Typed | Does |
| --- | --- |
| `/goal <objective>` | Set the goal (replacing any other) and start its first turn. Refused while a turn runs. |
| `/goal` or `/goal status` | Show the goal and how far it has got, in a toast. |
| `/goal pause` | Stop starting goal turns. A turn already running finishes. |
| `/goal resume` | Pick a paused or blocked goal up again with a fresh turn budget, and start a turn. Refused while a turn runs. |
| `/goal clear` | Drop the goal. A turn already running finishes. |
| `/goal -- <objective>` | Set the goal to exactly what follows, even a lone `status`, `pause`, `resume` or `clear`. |

The words are matched whole and in any case, so `/goal pause the build when
tests fail` sets a goal. Choosing `/goal` in the command menu (typing `/goal`
and Enter does) writes `/goal ` into the composer: finish it with an
objective or one of the words, or press Enter again for the status. It is the
one command that takes arguments: Enter on a draft that starts with `/goal`
and a space runs it as a command, even mid-turn, instead of steering the
turn with it, and so does Tab mid-turn instead of queueing it — a `/goal`
line never reaches the model as text. The typed line is not recorded as a
message: the goal's own cell is its echo.

**Esc** during a goal's turn interrupts the turn and pauses the goal.

## Where the design comes from

Two harnesses have the command, and this one takes a part from each.

- **Hermes** (`hermes_cli/goals.py`): the command surface — `/goal <text>`
  starts at once, `status`/`pause`/`resume`/`clear`, the `--` escape,
  refusing a new goal mid-turn, a **turn budget** (`goals.max_turns: 20`,
  the first turn counted) that pauses the goal when spent, and resume
  granting a fresh budget. Its visible cells (`⊙ Goal set`, `↻ Continuing
  toward goal (3/20)`, `✓ Goal achieved`) are where ours started.
- **Codex** (`codex-rs/ext/goal`): how the loop knows it is done. Hermes asks
  a second model after every turn; codex gives the working model a tool,
  `update_goal`, with `complete`, `blocked` and `paused` (the last only at the
  user's request), and audit rules: keep the whole objective, judge by
  evidence, mark complete only once every requirement is verified. Also from
  codex: three automatic turns that do nothing block the goal, a failed turn
  stops it, and Esc pauses it.

Hermes' judge doubles the requests and can disagree with the model doing the
work; codex's tool costs one short spec per request, which the prompt cache
carries. Codex's token budget and its `edit` subcommand are left out:
turns are what a user can count, and editing is `/goal <objective>` again.

## The loop

`Session::dispatch_after_turn` (`src/tui/turn.rs`) is the one place a turn
ends, whatever ended it. After it has dispatched what already waits — a
queued message first, then the follow-up turn for background completions —
it asks `App::continue_goal`, which decides with `goal::next_step`:

1. no goal, or one that is not `active` → nothing;
2. the last `goal::STALL_TURNS` (3) goal turns ran no tool → **blocked**
   (`Stalled`);
3. the turn budget is spent → **paused** (`BudgetSpent`);
4. otherwise the count goes up, a `Continued` note is recorded, and its text
   is the prompt of the next turn (`Session::start_goal_turn`).

A queued message is always answered first: the goal waits behind it and
continues after it. The stall count is derived from history, never kept: it
walks back through the goal's turns and counts those whose items hold no tool
call, and a typed message between them breaks the run.

A goal turn is a loop-initiated turn like the background follow-up
(`start_background_turn`): no `UserPromptSubmit` hook runs for it
(`mark_synthetic_turn`), and no user message is recorded — its prompt is the
goal note, which the derived context replays as a user-role
`<system-reminder>`.

The turn budget is the `/settings` row **Goal turns** (`goal_turns`; 20,
`0` for no limit). It is read when a goal is set or resumed and kept in the
goal, so changing it does not move a running goal's limit.

## State and history

The goal is `goal::Goal` — the objective, a `GoalStatus` (`active`, `paused`,
`blocked`, `complete`), the turns it has run, and its turn limit — held as
`App::goal`. Every change records a `HistoryItem::Goal(GoalNote)`: the event,
the goal after it, the text the model reads (empty when there is nothing to
tell it), and a timestamp. The state is **derived** from the newest note
(`App::reset_goal_from_history`) on `/resume` and on every rewind, so the
history is the record and `App::goal` a cache of it.

| Event | Status after | Model reads |
| --- | --- | --- |
| `Set` | active | the objective, the budget and the rules |
| `Resumed` | active | the objective, the turn, the rules |
| `Continued` | active | the objective and the turn, and on the last turn that it is the last |
| `Paused` | paused | that the user paused it |
| `Interrupted` | paused | that it is paused (the interrupt notice says why) |
| `BudgetSpent` | paused | that the budget ran out |
| `Failed` | paused | — (the error ended the turn) |
| `Stalled` | blocked | that no progress stopped it |
| `Reported` | what the model chose | — (the tool's result said it) |
| `Cleared` | none | that the user cleared it |

Every text is `goal::note_text`'s. The rules are codex's audit rules,
condensed: keep the whole goal in view, judge by evidence in the session,
call `updategoal` with `complete` only once every requirement is met and
verified, `blocked` when the work needs the user, `paused` only when the
user asks.

A note is recorded only **between turns**. A change made mid-turn —
`/goal pause`, `/goal clear`, the model's `updategoal` call — updates
`App::goal` at once (the footer shows it), and its note waits in
`App::goal_pending` until the turn ends; a user-role entry recorded in the
middle of a turn would split its tool calls from their results in the
derived context. `Session::commit_goal_notes` records the waiting notes and
commits their cells.

A **resumed** session never starts working on its own: an `active` goal
comes back `paused` (in memory, with no note), and `/goal resume` carries
on. A `complete` goal stays until it is cleared or replaced; the footer
drops it, and `/goal` says it was achieved. `/clear` drops the goal with the
conversation.

The notes are `<system-reminder>`s, so `/compact` keeps them among the
recent texts it carries over (`context::kept_texts`), and each continuation
states the objective again whatever the compaction kept.

The rollout record is `goal` (`ItemRecord::Goal`, `docs/sessions/resume.md`),
one line per note, the event and the status spelled as `goal` spells them
(`GoalEvent::as_str`, `GoalStatus::as_str`), the goal left out once cleared:

```
{"timestamp":"…","type":"goal","payload":{"event":"set","goal":{"objective":"make cargo test pass","status":"active","turns":1,"limit":20},"text":"<system-reminder>\nThe user set a goal with /goal. …","timestamp":"…"}}
```

An older build skips the record type, and this one skips a line naming an
event or a status it does not know, whole: half a goal is worse than none.

The typed `/goal …` line is not recorded as a message, so the `set` note is
what makes a session that only ever set a goal **list** in `/resume` and
`--continue`: it counts as user input and previews as `/goal <objective>`
(`session::preview_of`, `scan_head`; `docs/sessions/resume.md`).

## The tool

`updategoal` (`UpdateGoal` on screen, `llm::goal::run_goal_tool`) takes one
parameter, `status`: `complete`, `blocked` or `paused`. It is offered to the
lead agent whenever tools are, goal or none, because a spec that came and
went with the goal would break the prompt cache. It rides where the ask gate
does (`src/tui/models.rs`): every session someone is at the keyboard of, so
not a headless `-p` run, which can set no goal. Subagents are not offered it:
the goal is the user's, set in the main conversation.

It asks no permission and touches nothing but the goal; with no goal set,
`App::report_goal` ignores it. Its outcome carries the status
(`ToolOutcome::goal`) and `run_agent` sends it on as
`StreamEvent::GoalReported` after the tool's own result.

## On screen

- **Cells** (`ui::goal_note_lines`, `src/ui/goal_cell.rs`): a purple
  `● Goal set: …` and `● Goal resumed (turn 2/21): …`, a dim
  `↻ Continuing toward the goal (turn 3/20)`, amber stops that say why and
  end with what to type next (`● Goal paused: the turn was interrupted ·
  /goal resume to continue`, `● Goal blocked: 3 turns in a row ran no tool ·
  …`), a green `✔ Goal achieved in 3 turns`, and a dim `● Goal cleared`. In
  the Ctrl+O transcript a note also shows, dim under its cell, the text the
  model read.
- **Footer** (`docs/screen/footer.md`): `goal 3/20` in purple while active
  (`goal 3` with no limit), `goal paused` or `goal blocked` in amber.
- **Status** (`/goal`, `goal::status_line`): `Goal · turn 3/20:
  <objective>`, `Goal paused at turn 1/20: <objective> — /goal resume to
  continue` and its blocked and achieved forms, or `No goal set — /goal
  <objective> to set one`.

## Not in this version

- `-p` headless runs and a startup prompt send `/goal …` to the model as
  text.
- Backtracking (Esc Esc) lists typed messages only, so it cannot step back
  to a goal's first turn; it can step back past it, which drops the goal.
