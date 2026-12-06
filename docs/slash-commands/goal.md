# `/goal` — keep working toward an objective across turns

`/goal <objective>` hands the agent a standing objective. It works toward it
over as many turns as it takes: when a turn ends with the goal still active,
the next one starts on its own, until the agent reports the goal achieved (or
blocked), the user pauses or clears it, or its turn budget runs out.

```
❯ (the conversation so far)

◎ Goal set · 20 turns: Make the importer idempotent and cover it with tests

● I'll start with the importer's current behaviour…
  Done for 41s

◎ Goal turn 2 of 20
● Continuing: the second run duplicates rows because…
● UpdateGoal(complete)
  ⎿  Goal marked complete. No more goal turns will start: end this turn by…
● The importer is idempotent now; …
  Done for 1m 5s

◎ Goal achieved · 2 turns · 1m 46s
```

The design takes the loop and the completion audit from Codex and the turn
budget from Hermes Agent, and leaves out what only made sense in their
architectures. The two sections below say what each does, as far as it bears
on ours; *What we build* says what we took and why.

## What Codex does

Codex (`codex-rs/ext/goal/`) keeps one goal per thread: an objective, a
status (`active`, `paused`, `blocked`, `usage_limited`, `budget_limited`,
`complete`), an optional token budget, and the tokens and seconds used.

- **The loop is one rule:** whenever the thread goes idle with the goal
  `active`, the runtime starts an automatic turn whose input is a hidden
  user-role message — `continuation.md`, a 6 KB prompt — with the objective
  beside it as untrusted context. The first turn after `/goal <objective>` is
  itself such a turn.
- **The model decides it is done.** Three tools — `get_goal`, `create_goal`,
  `update_goal` — and only `update_goal`'s `complete`, `blocked` and `paused`
  are the model's to set; it cannot resume, re-budget or edit. The
  continuation prompt makes "complete" a requirement-by-requirement
  **completion audit** against current evidence, makes "blocked" wait until
  the same blocker has repeated for **three consecutive goal turns**, and
  forbids shrinking the objective to what fits.
- **The system stops it too:** the token budget (`budget_limited`, after one
  "wrap up" message injected into the running turn), a usage-limit error
  (`usage_limited`), any other terminal error, three consecutive empty
  automatic turns, or three turns whose execution tool could not run
  (`blocked`).
- **The user** pauses, resumes, clears, edits (`/goal edit`) or replaces it
  (with a confirmation for an unfinished goal). **Esc and Ctrl+C pause** it —
  the client sends the pause, because the extension ignores why the thread
  went idle.
- There is **no judge and no turn cap**. Queued user input runs before the
  continuation. The footer shows `Pursuing goal (2m)`, `Goal paused (/goal
  resume)`, `Goal achieved (…)`.

Weaknesses its own code shows: the model must count the three blocked turns
from history (no counter is injected); every automatic turn appends the same
1.5k-token prompt; the budget's wrap-up only lands if a tool call finishes
after the crossing.

## What Hermes Agent does

Hermes (`hermes_cli/goals.py`) sends `/goal <text>` as an ordinary user turn
and, after every completed turn, asks a **separate judge model** (temperature
0, one line of JSON) whether the goal is `done`, `blocked`, `continue` or
`wait`. On `continue` it appends `[Continuing toward your standing goal]`,
restating the goal, as a plain user message.

- The agent has **no tool**: it is only asked to *say* it is done or blocked,
  and the judge reads the turn's final reply — its first 4,000 characters.
- A **turn budget** (`goals.max_turns`, default **20**) pauses the goal when it
  is spent, and `/goal resume` grants a fresh one. Blocked, three unreadable
  verdicts, five judge errors and failing shell **quality gates** pause too.
- `/goal <text>` **replaces** an existing goal without asking, printing the old
  one. Control words (`pause`, `resume`, `clear`, `status`) match only the
  whole argument; `--` escapes an objective that starts with one.
- Failed, empty and interrupted turns are never judged — and never followed
  up, so the loop stalls silently after an error. Interrupt behaviour differs
  per surface.

## What we build

### The loop

**A clean turn end with the goal active starts the next goal turn** — after
the queued messages and the background follow-up have had their turn
(`Session::dispatch_after_turn`, `docs/input/queue.md`,
`docs/tools/background.md`). A real user message always beats the
continuation, and the goal carries on after it. The loop is driven from the
turn boundary, never inside `run_agent`: each goal turn is an ordinary turn
with its own summary, checkpoint, queue drain and Esc.

**The agent decides it is done, with Codex's audit, and a budget backs it
up.** We take Codex's in-band tool over Hermes' judge: the agent holds the
evidence (the judge saw only prose), it costs no second request per turn, and
it needs no second model. The judge's virtue — not trusting the agent's word
alone — is kept by mechanical stops that need no model at all: the turn
budget, the no-progress breaker, Esc and errors.

### Statuses

| Status | Footer | Continues? | Set by |
| --- | --- | --- | --- |
| `Active` | `goal 3/20` | yes, at every clean turn end | `/goal <objective>`, `/goal resume` |
| `Paused` | `goal paused` | no | `/goal pause`; **Esc**; a failed request; the agent (`paused`, only when the user asks); the tools turned off; a `/resume` or rewind of an active goal |
| `Blocked` | `goal blocked` | no | the agent (`blocked`); **three goal turns in a row with no activity** |
| `Limited` | `goal out of turns` | no | the turn budget, after its last turn |
| `Complete` | `goal achieved` | no | the agent (`complete`) |

`/goal resume` reactivates `Paused`, `Blocked` and `Limited`; from `Limited`
— or from a stop on the budget's last turn, which never reached it — it also
grants another full budget (`turn 21 of 40`). `Complete` is final: a new
`/goal <objective>` replaces it.

An error **pauses** rather than blocks (Codex blocks): the agent is not stuck,
the request is, and the note says which. Hermes' silent stall after a failed
turn is the bug this avoids — every way the loop stops leaves a note.

### Commands

| Input | Idle | While a turn runs |
| --- | --- | --- |
| `/goal <objective>` | `◎ Goal set` and the first goal turn starts | the goal is set now; its note and first turn follow the turn end (toast says so) |
| `/goal` | a toast with the status, turns, time and objective; with no goal, the composer gets `/goal ` to type one | the status toast |
| `/goal pause` | `◎ Goal paused` | the running turn finishes, then nothing follows |
| `/goal resume` | `◎ Goal resumed` and the next goal turn starts | the goal is active again and continues at the turn end |
| `/goal clear` | `◎ Goal cleared` | the running turn finishes, then nothing follows |

- **Control words match the whole argument, case-insensitively** (Codex and
  Hermes alike): `/goal Pause` pauses, `/goal pause the cron job` is an
  objective. `status` is an alias of the bare `/goal`. **`--`** before the
  objective sets exactly what follows, even a lone control word (`/goal --
  clear`; Hermes' escape), and `--` alone is the bare command.
- **Replacing** an unfinished goal needs no confirmation (Hermes): the new
  `◎ Goal set` note says it replaced one, the old objective stays in
  scrollback, and the first turn's prompt tells the agent the new objective
  supersedes the old. A modal confirmation (Codex) costs more than retyping
  an objective does. **Mid-turn**, the running turn was started for the goal
  it replaces, so an `updategoal` call it makes is about that one: the tool
  answers it from the old goal until the turn ends, and the app does not
  apply it to the new one (`App::goal_set_mid_turn`), whose first turn starts
  when the running turn ends.
- `/goal …` is caught on **Enter and on Tab** before the steer and queue
  branches (`App::goal_from_composer`), so it is never sent as a message —
  except in shell mode, where it is a command line. The draft is taken like a
  submission — large pastes expanded, `/secrets` values masked — and recorded
  for ↑ recall. A draft with **pictures attached** is refused with a toast
  and kept: an objective is text, and no goal turn could carry the picture.
- An objective is at most **4,000 characters** (Codex's limit) since every
  goal turn repeats it; a longer one is refused with a toast suggesting a file
  the goal can point to, and the draft stays to be cut down.
- **A goal needs the agent's tools.** With **Tools** off (`/settings`,
  `ALTER_ZERO_TOOLS=0`) the agent is never offered `updategoal`, so it could
  never report the goal done and every turn would run to the budget for
  nothing: `/goal <objective>` and `/goal resume` are refused with a toast and
  the draft kept. A goal running when the tools are turned off pauses at the
  turn's end (`◎ Goal paused · tools are off — turn Tools on in /settings,
  then /goal resume`).
- The palette row runs the bare form; there is no `/goal edit` — `/goal
  <objective>` replaces.
- **Esc on the idle composer keeps the app's ladder**
  (`docs/input/backtrack.md`): it rewinds to a message of the user's, and with
  none to rewind to it quits. A conversation `/goal` started has none — the
  command is not a message — so there the Esc after the one that paused the
  goal quits, as on a fresh screen or after only `!` commands; the session
  resumes with the goal paused. Making the goal a rewind target, or Esc a
  no-op while one stands, would change the ladder for one feature, and the
  `?` band's `esc` entry with it.

### Notes: what the user sees and what the agent reads

Every goal event is a **`HistoryItem::Goal`** note (`app::GoalNote`): the
event, the goal **after** it (the snapshot the rewinds restore from, the
`docs/tools/task-tools.md` pattern), the text the agent reads (often none), and
a timestamp. A note renders one `◎` line (`ui::goal_note_lines`), and Ctrl+O
shows the agent-facing text under it.

**Notes are recorded only between turns** — idle, or at a turn's end before
the next one starts. A change made mid-turn applies to the live state at once
(the footer and `/goal` see it, and the tool reads it) and **owes** its note to
the turn's end. An item recorded mid-turn would split the round it landed in
(`context::round_at`) and interleave with the streaming reply (invariant 4).

| Event | Line | What the agent reads |
| --- | --- | --- |
| Set | `◎ Goal set · 20 turns: <objective>` (`replaced` when it was) | nothing — the first turn's prompt carries it |
| Turn | `◎ Goal turn 2 of 20` (turn 1 has no line: Set just said it) | the turn's prompt |
| Resumed | `◎ Goal resumed` (`· 20 more turns` once the budget was spent) | nothing — the next turn's prompt says it |
| Paused | `◎ Goal paused` `· interrupted` / `· the request failed` / `· at your request` / `· tools are off` / `· the conversation was reloaded` / `· … rewound` | `[Goal paused] …`, except when the agent paused it |
| Cleared | `◎ Goal cleared` | `[Goal cleared] …` |
| Achieved | `◎ Goal achieved · 2 turns · 1m 46s` | nothing — its own call said it |
| Blocked | `◎ Goal blocked · needs your input` / `· 3 turns in a row ran no tool` | `[Goal blocked] …` for the breaker only |
| Limited | `◎ Goal out of turns · 20 of 20 used` | nothing — the last turn's prompt said it |

A note's text replays as a **user-role** message in place
(`context::derive_item`, the hook-note rule), plain rather than in a
`<system-reminder>`: the summarizer must see a goal's prompt, and it is never
sent reminders (`docs/context/background-compaction.md`). The last note's
text also counts among the user texts a compaction keeps
(`context::kept_texts`), so the objective survives a compaction that lands
mid-goal. Only the last — the running turn's prompt, or a stop's notice: every
turn's prompt repeats the objective, thirty of them would push the user's own
messages out of the kept budget, and the next goal turn opens on the full
prompt after a compaction anyway.

### The prompts

Each goal turn opens with a Turn note whose text is the turn's prompt
(`goal::turn_prompt`, `prompts/goal*.md`). It always carries a header with a
**turn counter** — `[Goal turn 3 of 20]` — so the three-turn blocked audit no
longer depends on the agent counting its own history (Codex's weakness), and
the objective inside `<objective>` tags, quoted as data.

- **The full prompt** (`prompts/goal.md`) — Codex's continuation prompt,
  condensed to its load-bearing rules: keep the whole objective, work from
  evidence, the no-progress rule, the completion audit, the blocked audit,
  "paused only when the user asks". Its first line says why the turn exists:
  the goal was **set**, **replaced** or **resumed**, or a refresh.
- **The short prompt** (`prompts/goal_continue.md`) for the turns in between:
  the header, the objective, and the two rules that decide when to call
  `updategoal`. Twenty full prompts would append ~9k tokens of the same text.
- **Which one:** walking back from the end of history, the full prompt is due
  when a Set or Resumed note, a compaction marker or the start of history
  comes before a Turn note that carried the full prompt
  (`App::begin_goal_turn`) — derived, so it survives every rewind.
- **The budget's last turn** appends `prompts/goal_last_turn.md`: no new
  substantive work, summarize, list what remains, give the next step. It
  always lands, unlike Codex's mid-turn wrap-up, because the last turn is known
  before it starts.

The objective is not escaped (code reads badly as `Vec&lt;u8&gt;`); only a
literal `</objective>` inside it is neutralized.

### The agent's tool: `updategoal`

```json
{"status": "complete" | "blocked" | "paused"}
```

One tool, Codex's asymmetry: the agent can say *done*, *stuck* or *paused at
the user's request*; it cannot set, resume, re-budget or edit a goal.
`get_goal` is unneeded — every prompt restates the objective — and
`create_goal` would let the agent start a loop the user never asked for. Its
wire name follows the task tools' (`updategoal`, shown as
`● UpdateGoal(complete)`), and its schema prose is one sentence and one
parameter line (`llm::goal::goal_spec`, AGENTS.md *Tool schema prose*): the
goal turn's prompt carries the rules for each status.

- **Offered to the main agent whenever tools are on**, like the task tools
  (`LlmBackend::with_goal`, attached beside `with_tasks`): a tool list that
  changed when a goal was set would rebuild the backend and break the prompt
  cache at the moment a long run starts. Subagents, `/compact` and headless
  runs never get it — none can own a goal. It never asks permission: it
  changes nothing outside the session.
- **The executor** (`llm::goal::run_goal_tool`) answers from the shared
  `goal::GoalRegistry`, which the boundary keeps in step with the app's state
  (`Session::sync_goal_registry`) — except while a goal set mid-turn waits for
  the turn's end, when it keeps the goal that turn was started for. It
  applies the same pure transition the app does (`goal::apply_update`) and
  answers what happens next (`Goal marked complete. No more goal turns will
  start: end this turn by telling the user what was achieved.`), or why
  nothing changed (`No goal is set. Only the user can set one, with
  /goal.`).
- **The call is an ordinary tool call** — a cell, a record, a context pair —
  so nothing downstream needs a special case. When it resolves green the app
  mirrors it onto its own state (`App::mirror_goal_call`) and owes the note
  for the turn's end. Rewinds re-apply such calls after the last note, so a
  session that quit before its note still knows the goal was achieved.

### The budget and the breaker

- **Turns:** a goal gets the **Goal turns** row's budget
  (`SessionSettings::goal_turns`, `docs/config/settings.md`): **20** goal
  turns unless `/settings` says otherwise (Hermes' `goals.max_turns` and its
  default, `goal::DEFAULT_GOAL_TURNS`), `0` for no limit. The row is read when
  a goal is set and when `/goal resume` grants a fresh budget, and kept in the
  goal, so a change reaches the next goal and leaves a running one's limit
  where it is. Only the goal's own turns count — a user's
  message in between is not charged (Hermes charged it). After the last one
  ends with the goal still active it becomes `Limited`. A goal stopped on
  that last turn — an Esc, a failed request, the agent's `blocked` — never
  gets there, but its budget is spent all the same: `/goal resume` grants it a
  fresh one too, rather than running turn 21 of 20.
- **No progress:** a goal turn that runs no tool — no tool call, task or
  agent — and takes no message the user steered into it is idle; three in a
  row (`goal::STALL_TURNS`) block the goal. Codex's empty-turn breaker counts
  text as activity; this one does not, as on the `feat/goal-command` branch,
  so a loop that only talks stops too — an agent that says it is done in prose
  instead of calling `updategoal`, or asks a question with nobody there to
  answer it — after three turns rather than at the end of its budget, or never
  with no limit set. A turn that only writes text has moved nothing on disk,
  and the one tool call the end of a goal needs is `updategoal` itself.
- **Time and tokens** add up the goal's own turns' summaries (`Done for 41s`,
  the billed tokens, an interrupted turn's estimate with them): the status
  toast shows the time, the Achieved note both.

### State, rewinds and `/resume`

The app's live goal (`App::goal`) is the source of truth; the registry mirrors
it for the tool thread, and the notes record it.

- **`/clear`** drops the goal with the conversation. **Esc-Esc backtrack and
  `/resume`** re-derive it (`App::reset_goal_from_history`): the last note's
  snapshot, then what came after it as the turn's end would have settled it —
  the green `updategoal` calls, and the close of the goal turn the note
  opened. A goal that comes back `Active` comes back **`Paused`** — nothing
  starts a turn on its own after a resume or a rewind (Codex pauses on exit
  for the same reason) — with a Paused note of its own where the conversation
  now ends (`· the conversation was reloaded`, `· the conversation was
  rewound`): the agent reads that the goal no longer runs, where its context
  would otherwise end on a goal turn's prompt saying the next starts on its
  own, and a later restore starts from that note instead of charging the
  turns after it to the goal turn before. The footer shows it too, and a
  `/resume` that brings a paused goal back toasts `Paused goal restored —
  /goal resume continues it`.
  A note still owed when the session quits mid-turn is lost with the turn,
  and the goal comes back from the note before it.
- **The `/resume` picker and `--continue`** list a conversation `/goal`
  started under `/goal <objective>` (`session::preview_of`): with no message
  of the user's in it, it would not list at all otherwise
  (`docs/sessions/resume.md`).
- **The rollout** records each note as a `goal` line (`session::GoalRecord`):
  the event by name with its one detail (`reason` for a pause or a block,
  `replaced`, `full`, `granted`), the goal after it with its status by name
  (`active`, `paused`, `blocked`, `limited`, `complete`), the agent's text and
  the timestamp. Every field but the event is optional and omitted when it
  says nothing, so a later field never breaks an old rollout, and an old
  build skips the unknown record type. A line naming an event, reason or
  status this build does not know — a later build's — is skipped whole,
  and the goal comes back from the note before it.

  ```json
  {"timestamp":"…","type":"goal","payload":{"event":"paused","reason":"interrupted","goal":{"objective":"Fix the importer","status":"paused","turns":4,"max_turns":20,"secs":95},"text":"[Goal paused] …","timestamp":"03:20 PM"}}
  ```

### The footer

While a goal exists the footer's chain ends in a goal segment: `goal 3/20`
in the accent while active (`goal set` before its first turn, `goal turn 3`
with no limit), `goal paused`, `goal blocked` and `goal out of turns` in the
warning colour, `goal achieved` in green (`ui::footer_line`,
`docs/screen/footer.md`). Like the shells count it is the first thing an
overflow cuts.

### Left out, and why

- **The judge, quality gates, contracts, subgoals and wait barriers**
  (Hermes): each is a second machine around the loop. The audit prompt and the
  mechanical stops cover the failure the judge exists for; a shell gate is a
  command the agent can be told to run in the objective.
- **Token budgets** (Codex): the turn budget is provider-agnostic and known in
  advance, which is what lets the last turn wrap up; tokens are still counted
  and shown.
- **A replace confirmation and `/goal edit`** (Codex): see *Commands*.
- **Headless** (`-p`): it parses no slash commands, so it has no goals.

## Testing

- **Pure units** (`goal::tests`): command parsing (control words, case,
  `status`, whitespace, an objective that starts with a control word), the
  transition table, `apply_update`'s answers, the prompt builders (full,
  short, last turn, no limit, the `</objective>` guard).
- **App** (`app::tests::goal`): each command idle and mid-turn (owed notes),
  the continuation decision, which prompt each goal turn opens on, budget and
  breaker, Esc and error pauses, the mirror, every rewind (`/clear`,
  backtrack, `/resume`), Enter and Tab interception (not in shell mode), ↑
  recall, the refusals.
- **Context, session, UI**: a note's replay and its place in kept texts; the
  rollout round trip and an old record; the note lines, the transcript cell
  and the footer segment on a `TestBackend`.
- **The offline demo** (`docs/testing/dummy-backend.md`): a goal turn's
  request selects the `goal` scenario, first in the table, whatever its
  objective mentions; its turns read their number off the counter — the
  first works, a later one calls `updategoal` and completes, and an
  objective that says "blocked" reports blocked. The call is answered by the
  real executor against a copy of the goal the boundary synced to the tool
  (`DummyAi::with_goal`), so a boundary that never synced one answers red,
  as live.
- **Smoke** `scripts/smoke/phases/180-goal.sh`: a goal set, its first turn
  starting at once, the second on its own while the footer reads `goal
  2/20`, the agent's call ending it (`goal achieved`) with no third turn, and
  the bare `/goal`'s toast; Esc on a goal turn pausing it and `/goal resume`
  running it to the end; an objective the agent cannot move reported
  blocked; `/goal pause` typed while a goal turn runs (a slower demo, so it
  lands mid-turn) toasting and showing in the footer at once, its note
  waiting for the turn's end and nothing starting behind it, then a quit and
  `--continue` bringing the goal back paused — notes replayed, the restore
  toast, no reload note, no turn of its own — and `/goal clear` dropping it.
