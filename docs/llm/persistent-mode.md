# `/persistent` — codex's persistent mode

> This is about **how long** a ChatGPT model works before it hands the turn
> back. How hard it thinks is `docs/llm/reasoning.md`, how fast it is served
> is `docs/llm/fast-mode.md`, and the sign-in and wire format under all three
> is `docs/providers/chatgpt.md`.

Some ChatGPT models have a mode for long-running work: the model keeps its
turn open, watches what it started, waits between checks, and ends only when
the work is done and verified or needs the user. This page covers how the TUI
learns which models have it, the command that switches it, what the request
and the conversation carry, and the three tools it works with: `current_time`,
to plan by, `sleep`, to wait, and `send_message_to_user_async`, to tell the user
something and go on.

```
❯ watch the deploy and tell me when it's live

Ran 1 shell command (ctrl+o to expand)

● Still rolling out. I'll check every couple of minutes.

● Sleeping… (ctrl+o to expand)
  ⎿  for 2m (41s) (ctrl+b to stop waiting)

⣀⣀⣛⣀⣀⣀⣀⣀ Hatching… (52s · ↓ 7k tokens · esc to interrupt)

────────────────────────────────────────────────────────────────
❯
────────────────────────────────────────────────────────────────
  ◆ gpt-6.3-astra persistent (chatgpt-codex)
  ▸ ~/alter-zero ⎇ main                                  ⏵⏵ auto
```

`/persistent` turns the mode on for the session and off again. The row is in
the palette, behind `/plugins`, only while the active model lists the mode, as
a speed tier's row is. With any other model `/persistent` finds no command, and
Enter does what it does for any other miss.

## What codex does (findings)

Read out of `openai/codex` (`codex-rs`), the reference this ports:

- **The gate.** A model has the mode when its `/models` record's
  `supported_reasoning_levels` lists `persistent`, beside `low` … `max`. In
  codex it *is* a reasoning effort (`ReasoningEffort::Persistent`).
- **The wire.** The Responses API calls it `disabled`:
  `reasoning: {"effort": "disabled"}`
  (`protocol/src/openai_models/reasoning_effort.rs`). Nothing else on the
  request changes, and there is no header for it.
- **The instructions.** Turning it on puts developer instructions into the
  conversation, the model record's own
  (`model_messages.persistent_instructions`) or a built-in fallback, and turning
  it off a notice that they no longer apply
  (`core/src/context/world_state/persistent_mode.rs`). Each turn adds the
  record's time budget: a paragraph asking for 24 hours to be used fully, and a
  deadline that renews itself every twelve.
- **The tools.** A `clock` namespace: `curr_time`, and `sleep`, 1 ms to 12
  hours, which ends early when input arrives
  (`core/src/tools/handlers/sleep.rs`). Before every request the model is
  told the time. Beside them `send_message_to_user_async`, whose message is
  shown as any reply is, and neither ends the turn nor waits
  (`core/src/tools/handlers/send_message_to_user_async.rs`). It is off unless
  the model's record turns it on (`experimental_supported_tools`), as
  `gpt-6.3-astra`'s does.
- **No loop.** codex never continues a persistent turn on its own. A reply
  that calls no tool ends the turn, as always. What keeps it going is the
  model, told to and given a way to wait.
- **The UI.** `/persistent` toggles it, and off goes back to the effort that
  was set before. It is offered while any listed model has the mode, and with
  another model in use it opens a picker of those that do. A bare `/goal` turns
  it on too. The mode is never written to `config.toml`: a new session starts
  without it, one from `/clear` or `/new` included, and a resumed or forked one
  keeps it. The footer reads `∞ Persistent`, then `∞ Sleeping` during a sleep.

## What we build

The same mode over this crate's own seams, most of them `/fast`'s:

| | speed tier (`docs/llm/fast-mode.md`) | persistent mode |
| --- | --- | --- |
| detected from | the record's `service_tiers` | `persistent` in the record's `supported_reasoning_levels` |
| pure state | `SpeedState` on `App::speed` | `ThinkingState::persistent` on `App::thinking` |
| switched by | each tier's own command (`Action::SetSpeed`) | `/persistent` (`Action::SetPersistent`) |
| rides the request as | `service_tier: "priority"` | `reasoning: {"effort": "disabled"}` |
| told to the model | never | a note in the conversation, and the two tools |
| shown | after the thinking mode | in the thinking mode's place |
| kept in | `config.json` and the conversation's own rollout | that rollout alone |
| applies from | the *next* turn; off, the running turn's next request too | the *next* turn |

### A switch beside the ladder, not a rung on it

codex lists persistent as one more effort. Here the ladder is shared by every
provider and walked by Ctrl+T, so a rung would put a mode that runs for hours
one key press past `max`, and would leave "what level was I on" to be
remembered separately. So the mode is a switch beside the level:

- `ReasoningSupport::can_persist` says the model lists it.
- `ThinkingState::mode` stays the level it was.
- `ThinkingState::persistent` says the mode is on.

Turning it off returns to the level by construction. Ctrl+T and `/effort` do
not offer it, and choosing a level leaves it. In the mode, Ctrl+T's first press
goes to the level behind it and the next ones cycle as always. `/effort` opens
with its knob on that level and no level marked current, says under its title
that any level turns the mode off, and Enter does so on every one of them.

### Detection

`llm::models` reads the entry out of the ladder it already parses, on the
ChatGPT branch alone. No other provider's record has the mode, whatever its
levels are called.

`can_persist` is `Option<bool>`: `None` in every other provider's record, and in
a ChatGPT selection saved, or a `/model` list kept, before this feature. A
session on the ChatGPT provider that finds `None` in `config.json`, in a rollout
or in the row it just picked asks the listing once
(`ReasoningSupport::owes_codex_modes`), on the capability probe that
descriptions, vision and speed tiers already use (`docs/llm/reasoning.md`), and
saves the answer. A listing without the model answers `false`, so a hidden model
is not asked about at every launch. No other provider is asked
(`ProvidersFile::lists_codex_modes`).

### On, off, and what keeps it

`App::toggle_persistent` moves the pure state and hands the loop
`Action::SetPersistent`. `Session::set_persistent` rebuilds the *next*
turn's backend, records the choice, asks the listing what the model is told in
the mode (*What the model is told*), and raises a toast: `Persistent mode: on
— Keep working on long-running tasks` or `Persistent mode: off`. It works
mid-turn as Ctrl+T does. The running turn stays in the mode it opened in,
whatever the switch says by now, so the toast then reads `Persistent mode: on,
from the next turn`, or `off`. A turn whose request has yet to go out takes the
switch along, and the toast says nothing of the next one.

The mode belongs to the conversation, as in codex:

- **`config.json` never has it.** The entry keeps the level and that the
  model lists the mode. A new session starts without it, whatever the last
  one did: hours of work on a plan's allowance are asked for each time.
- **The rollout has it.** The `model` record carries `"persistent_mode": true`
  while it is on (`docs/sessions/session-model.md`), so `/resume`,
  `--continue` and `/fork` come back in the mode. So does `-p --continue`, and
  that run then lasts as long as its work does; codex's `exec resume` makes no
  exception for it either.
- **`/clear` and `/archive` end it.** The conversation they start is a new one,
  as from a new session. The one they put away keeps the mode for its resume.
  The level, the tier and the model are the session's and stay, but for a
  level that is itself the conversation's (`docs/llm/ultra.md`).
- **Another conversation** taken up with `/resume` is in the mode only if it was
  left in it. That holds too where it goes on with the session's model, because
  its file names none or the one it names can't be had
  (`Session::restore_session_model`). A switch made on such a stand-in is the
  conversation's as well, and its file says so beside the model it still names
  (`docs/sessions/session-model.md` *Restoring it*).
- **A `/model` switch** within a conversation keeps it when the new model lists
  the mode, and drops it otherwise. A resume and a fresh reading of the model's
  record go by the same rule (`llm::reasoning::stays_persistent`).
- **A model nobody has asked about yet ends nothing.** One that `ALTER_ZERO_MODEL`
  names may be in no file, and a row from a `/model` list an older build kept
  does not say whether it has the mode. The probe that is out for such a model
  does, so until it answers the mode is held (`App::hold_persistent`): not on,
  and not over. A level chosen meanwhile, another conversation or a listing that
  fails ends the hold.
- **It needs tools.** With **Tools** off in `/settings` the model has nothing to
  work or to wait with, so `/persistent` answers `Persistent mode needs tools.
  Turn on Tools in /settings`, as `/goal` does. Turned off later, the setting
  puts the mode aside (`App::is_persistent`): the footer and the request are at
  the level, and the next turn takes the instructions back. It is on again with
  the tools, and the conversation's record keeps it throughout.

`App::clear_conversation`, which every one of these but the `/model` switch
passes through, turns it off, and `Session::follow_modes` rebinds the backend
to whatever the conversation that took the screen was left in.

### The wire

`ModelConfig::persistent` makes the Responses builder send
`{"effort": "disabled", "summary": "auto"}` in place of the level. The
backend refuses the listing's own word: `"persistent"` is a 400.

Only the main conversation is persistent. Everything asked beside it runs with
the switch cleared, at the level or with no effort as it always did:

- **subagents and forks**, which have a task to finish and a report to give;
- the **`/compact`** summary and background compaction;
- the **auto mode classifier**, the **thread title**, a **recap** and a
  **prompt suggestion**, whose configs already drop the thinking mode.

### What the model is told

The effort alone changes little. Asked to wait for a build, the live model at
`disabled` with no instructions does what it does at any level; with them, it
says it is watching and sleeps.

**The model's own instructions come first**, as in codex: OpenAI writes them for
the model and changes them without a release of this app. `llm::models` reads
them beside the level (`ReasoningSupport::persistent_instructions`), and
`persistent::note` gives them as far as they hold here:

- **What only codex has is left out**, a paragraph at a time: its *Up Next* line,
  set with a tool nothing here offers, and the deadline some records write out
  as a date, the same day for every conversation.
- **Its clock goes by what this app calls it.** Where they have the model read
  `clock.curr_time`, it is told of `current_time`, and of `sleep` for
  `clock.sleep`.
- **What they make of the time a turn gets follows them** (*The time budget*).
  Without one the paragraph on how its deadline renews itself is left out too.
- **One line is added**: the mode changes how long the model works, never what
  it may do without asking.
- **Their message tool is this app's** (*Telling the user*). They call it
  `functions.send_message_to_user_async`, `functions` being where a model finds
  every function it is offered. Five models in the catalog codex ships with,
  none of which lists the mode yet, have a text that knows it by an older name,
  `functions.send_user_message_async`, and are given this one.

`prompts/persistent.md`, this app's own text, stands in where the record gives
none, an empty or an endless one (over 32 KiB), or can't be read. It would too
where a record's text worked through a tool only codex has, since the paragraphs
that say so can't be left out without the point of them. None does today.

**No file keeps them.** They run to five kilobytes, `config.json` has an entry
per directory and every conversation a `model` record, and a copy goes stale.
So a session has them from its own look at the listing: the probe that learned
the model has the mode, the `/model` page it was picked on, or else one asked
for as the mode goes on or a conversation is resumed in it
(`App::owes_persistent_instructions`).

**The first turn waits for that answer**, for five seconds at most
(`Session::request_waits`), because a turn in the mode can run for hours on
what it opened with. The live listing takes about half a second, so only a
message sent right behind `/persistent` or a resume is held at all: it is on
screen with its turn under way, and Esc takes it back. A `-p` run waits the same
way before it submits its prompt (`Session::settle_persistent`). A listing that
fails holds nothing up. A conversation that was told already waits for nothing
and goes on with what it was told, but for two things. One is the mode itself,
while it is still held: an answer that comes too late leaves that one turn at
the model's level, told so, and the next one is back in the mode. The other is a
deadline an earlier turn was given, since how long the next one has is the
record's to say.

All of it travels as cell-less hook notes (`docs/extensions/hooks.md`), wrapped
as the goal's are:

```
<alter_zero_internal_context source="persistent_mode">
…
</alter_zero_internal_context>
```

The rules are the notes' own (`src/mode_notes.rs`, `src/app/mode_notes.rs`), and
`ultra`'s instruction goes by them too (`docs/llm/ultra.md`):

- **When.** `App::sync_mode_notes` runs as a turn opens, before the
  user's message is recorded, and compares the mode with what the
  conversation was last told. On and not told: the instructions. Off and
  still told: a few lines that take them back, with the time and the deadline
  they gave. A toggle on and off between two turns says nothing. It runs again
  as the request is derived, for a turn that opens on no message (a background
  notice, a goal's next round), one that waited for the listing and one the mode
  was switched under while it waited to start. The note of the last two stands
  behind their message.
- **Other instructions take the place of the first**, as in codex. Where the
  conversation was last told something else than the model's record now says, the
  turn opens on the record's text, under a line saying that it replaces all
  earlier ones (`persistent::replacement`). That is after a `/model` switch to
  another model with the mode, when the listing's text has changed since, or when
  the first turn worked by this app's own because the listing was late or failed.
  A record this session has yet to read replaces nothing.
- **What it was told is derived**, never stored: `mode_notes::in_force` reads the
  newest of a mode's notes still in the context, so a rewind or a resume needs
  nothing of its own.
- **Where.** At the frontier, never in the system prompt or the leading
  reminder, so the cached prefix stays whole (`docs/llm/prompt-caching.md`).
- **It leaves with its message.** An undone, refused or rewound message takes
  the note that came with it along, ahead of it or behind
  (`App::withdraw_mode_notes`), and the next turn says it again if it still
  holds. What is left is counted after that (`App::history_rewritten`): the
  transcript keeps the rows of that many items
  (`docs/rendering/tool-view-performance.md`), and would reach past the end of
  the history if the note were among them.
- **After a compaction.** The summarizer never reads the notes. A turn that a
  background compaction lands in goes on working by the instructions, and to its
  deadline, so they are restated behind the summary, word for word, unless the
  tail it kept still has them (`docs/context/background-compaction.md`). A
  `/model` switch meanwhile is the next turn's. After a `/compact`, or a background
  summary that lands between turns, the next turn finds them gone and opens on
  them again. Said at once, they would stand behind the answer a headless run
  ends on, which would then print none.

### The time budget

A record can give every turn in the mode time, and `gpt-6.3-astra`'s is the one
that does: 24 hours, to be used fully. It is what has the model check and
improve its work where it would have stopped, so it is told here as codex tells
it (`llm::reasoning::TimeBudget`, `persistent::TurnDeadline`).

**What to make of it** is the record's own paragraph, and a part of the
instructions. So whatever takes those back, replaces or restates them does the
same for it. A budget is taken whole or not at all: one without a length, a
deadline to give or a word on what it is for is none.

**When it ends** is a note of its own, said as each turn opens, ahead of its
message:

```
It is now Friday 2027-01-01 17:00:00 +08:00.
The task deadline is Saturday 2027-01-02 17:00:00 +08:00.
```

- **The sentence is the record's**, with the deadline where it has
  `{{ deadline }}`. codex says it alone, since it tells the time before every
  request. Here the time it is stands beside it, and in the answer to every
  `sleep`, both in the one format (`persistent::clock`).
- **Every turn gets all of it, from its own start.** A message sent after a turn
  of six hours is given 24 again. Where the conversation still carries an
  earlier deadline, the new one ends on `This replaces the previous task
  deadline.`
- **A turn that runs on is given more**, as often as the record says, every 12
  hours. The turn's own thread does it: handed the deadline as the turn starts
  (`App::hand_deadline`, over the queue that hands it the user's messages,
  `docs/input/queue.md`), it looks at the clock before each request. One that is
  due counts from then, so a wait that ran past two of them is followed by one
  deadline. No interval, or one of 0: the first deadline is the last.
- **It goes with what gave it.** The mode's off note and other instructions both
  end it, and so does a turn on a model whose record gives no time.
- **One from before a resume or a rewind never stands**, since it may have
  passed, or was given to a turn that is no more. After a resume the first turn
  waits for the listing, as for the instructions, and where that fails says `The
  task deadline given earlier no longer applies.`
- **A compaction** that lands in the turn restates it: the same deadline, at the
  time it is by then.

It is for the model to plan by. Nothing ends a turn that passes it.

### The time: the `current_time` tool

A model that has worked for an hour without a wait knows its deadline and not how
near it is. `current_time` tells it, offered where `sleep` is: to the main
conversation while the mode is on. It takes nothing and answers at once, in the
one format: `It is now Thursday 2026-12-31 14:05:12 +08:00.`

- **It is codex's `clock.curr_time`**, which `gpt-6.3-astra`'s time budget has the
  model read after thinking for long. codex answers in UTC, and offers it outside
  the mode as well. There is no deadline there, and a model that wants the time
  has `date`.
- **There is no reminder before every request**, as codex has in the mode. Each
  would stay in the conversation, at every check of a wait of hours. The model is
  told the time as a turn opens and behind every `sleep`, and asks in between.
- **It is no work.** It asks no permission, auto mode's reviewer is shown nothing
  of it, and a goal makes no progress by it. A fork, offered the lead's tools, is
  refused it.

A `sleep` of 0 seconds answers with the time as well. That was the way to ask at
first, and the record's words had to be bent to it.

### Waiting: the `sleep` tool

Offered to the main conversation while the mode is on, and only then.
`{"seconds": 120}`, up to codex's ceiling of twelve hours; a longer one is cut
to it, and `0` returns at once with the time. It blocks the turn's own thread
on one bell (`docs/performance/idle-cpu.md`) and ends at the first of:

| what ended it | what its cell says | what comes next |
| --- | --- | --- |
| the time passed | `Slept 2m` | |
| a message, an edit of the goal, or news of a background command, an agent or a server's task | `Woken after 34s by new input` | that input, right behind the result |
| Ctrl+B | `Woken after 34s: the user ended this wait` | |
| Esc | `Interrupted by user` | nothing: the turn is over |

The model reads the first three with the time behind them: `Slept 2m. It is now
Thursday 2026-12-31 14:05:12 +08:00.`

`sleep` does not say which input woke it: that is read where it always is, at
the next round's top. It only sees that something is waiting there, on the
steer queue (`docs/input/queue.md`) or the notice board
(`docs/tools/background.md`), and returns at once if something already was.

It asks no permission. Auto mode's reviewer is shown it between the actions it
parted, with how long it really was: "check it every ten minutes" is a limit the
user set, and two checks with no wait between them read as breaking it
(`docs/tools/permissions.md` *The session so far*). It is no progress on a goal:
three turns that only wait and give the same answer stall it
(`docs/slash-commands/goal.md`). A subagent is never offered it. A fork is
offered the lead's tools and refused this one, as it is the lead's others
(`docs/agents/fork-agent.md`).

### Telling the user: the `send_message_to_user_async` tool

A reply with no call beside it ends the turn. So a model asked something in the
middle of a watch, and answering it in so many words, would end the watch with
its answer. This is how it says something and works on, offered where `sleep` is:
to the main conversation while the mode is on.

`{"message": "**Publish to production?**"}` returns at once. What the user
writes back is a message like any other, which ends the wait it finds the turn
in. Routine progress needs no call: that is the text beside the next one.

- **It is shown as a reply**, whole, behind a reply's `●`, and counts as one
  wherever the agent's words are read (`ToolCall::sent_message`): `/copy`, a
  recap, the expanded `/resume` row, and a `-p` run's answer, log and
  `agent_message` items (`docs/cli/headless.md`). In the history it stays the
  call it was, so the next request repeats it as the model made it. Until it is
  sent, or where a hook blocked it, it is a call's cell:
  `● SendUserMessage(**Publish to production?**)`.
- **It is sent before a `PostToolUse` hook hears of it**, and is on screen from
  then on, however long the hook takes: the user can answer it meanwhile, and Esc
  under the hook leaves it sent.
- **The model reads codex's answer**, `{"accepted":true}`.
- **What the user had already written is no reply to it.** A "yes, go on" to
  something else would be the next thing the model reads after its question, and
  would pass for the answer. So the messages that wait as one of its own is sent
  are marked (`SteerQueue::cross`, `QueuedMessage::crossed`), those held for the
  next turn with Tab or with a picture as well (`App::cross_queued`), and a note goes in
  ahead of them: `The user wrote their next message before they saw the last one
  you sent them.` It is said as they are read, in the turn or as the next one
  opens on them, and never in the call's answer. The user can take a message
  back with Alt+Up and write another, which does answer.
- **The user's message says what it answers** (`Message::answering`): the last
  message sent to them that they haven't answered, unless something else has been
  put to them since, and what the agent has said after it. That is taken down as
  they press Enter, off what is on their screen (`App::answered_now`), because
  the turn reads the message only at its next round. By then it may stand behind
  another question, one they never saw. Auto mode's reviewer is shown it
  (`docs/tools/permissions.md` *The session so far*), which is what lets a
  question asked from the middle of a turn clear a deploy.
- **It can be the turn's last word.** A model that has sent what it had to say
  may end on an empty reply, which is asked for again anywhere else
  (`docs/llm/unfinished-replies.md`). Here the turn is over, its `Stop` hook
  hears the message, and a `-p` run prints it. Only the tick that finishes the
  task list may stand beside it or behind it, and what the model says with that is
  a newer last word. A task left open is still to do, on a list from an earlier
  turn as well, and an empty reply is asked for again, once: a model that waits
  for the user says its message again, and would do so each time. Any other call brings back
  something to answer for, and so does a hook with words on the message itself: a
  goal marked complete asks for a report.
- **It asks no permission**, is no action to that reviewer, which is told only
  that one was sent, and no progress on a goal (`docs/slash-commands/goal.md`). A
  subagent is never offered it, and a fork is refused it: its report is how it
  tells anyone anything.
- **Nothing rings.** The app raises no desktop notification, so a user who is
  away finds the message when they are back. A `PostToolUse` hook matching
  `SendUserMessage` is where to send one from (`docs/extensions/hooks.md`).

### What the user sees

- **The footer** reads `persistent` where the level was, in the same colour:
  the row says what the next request carries, and it carries no level. An
  agent's session view shows the level, which is what the agent runs at.
- **A sleep** joins the collapsed tool group (`docs/tools/tool-groups.md`), so
  a loop that checks and waits for hours stays one line: `Ran 3 shell commands,
  slept 3 times`. While it runs, `● Sleeping…` over `⎿  for 2m (41s)`, with
  `(ctrl+b to stop waiting)` after three seconds, the hint every wait has. The
  group says it is asleep only then: awake again, its headline is the clauses.
  With **Verbose output** on it is a cell of its own, `● Sleep(2m)` over
  `⎿  Sleeping… (41s)`.
- **A look at the clock** joins that group as well, `checked the time` once
  however often, and is `● CurrentTime()` over the time with **Verbose output**
  on.
- **A message the model sends** as it works is a reply like any other.
- **The notes** show nothing where they are said: the toast and the footer did.
  Ctrl+O has each under a dim `Persistent mode on` or `Persistent mode off`, a
  turn's deadline under `Task deadline`, and one that is taken back under `Task
  deadline withdrawn`. Ctrl+D has them with the rest of the context.
- **`/model`** names the mode among the highlighted model's facts, `Fast mode ·
  Persistent mode`.

## Verified live

Against a signed-in Pro account on 2026-12-31. One of its models,
`gpt-6.3-astra`, lists the level, described `Keep working on long-running
tasks`; its default is `medium`.

| `reasoning.effort` | `gpt-6.3-astra` | other models |
| --- | --- | --- |
| `disabled` | 200 | 200 on two, 400 on `gpt-5.6-luna` |
| `persistent` | 400 | |

So the listing is the gate, not what the backend happens to accept. The
prompt cache survives the switch: on a 6,800-token prefix, a note added at the
end, one more tool and a change of effort each kept about 6,780 tokens cached,
where a change to the first message kept none.

This app's own text, sent as a user message with the `sleep` spec:

| the conversation | the reply |
| --- | --- |
| a build at step 3 of 40 | says it is watching, then `sleep {"seconds": 60}` |
| the build finished | reports it and ends the turn |
| woken by an unrelated question | works on the question, the watch still pending |
| `hi` | greets, and ends the turn |

Then the app itself, on the same account and that text. Asked to run a script
every 15 seconds until it said ready, it slept between checks, answered a
question sent in the middle of one without ending its turn, and ended it when
the script did: 57 seconds, 24.4k of 29.5k tokens read from cache. Resumed with
`--continue` it was still in the mode, and a background command that finished
woke it 22 seconds into a sleep of a minute. The turn after the mode went off
ran at `medium`, 4.4k of its 4.7k tokens from cache.

On the model's own instructions it did the same tasks as well: a watch like
that one with its question, a small module to write and check, and `hi`,
greeted and no more. One run each, they took 1m 37s and 50k tokens for the
watch, where this app's text took 1m 22s and 38k, and 23s and 17k for the
module, against 22s and 16k. Most of it was read from cache.

The model's own 24 hours and the message tool came after that, and ran on the same
account in auto mode on 2027-01-01. Told to check a script every 8 seconds and to
publish once it said ready and they had agreed, the model asked for the go-ahead
after the first check, took a "yes, go ahead" in the middle of the watch for the
answer, worked out 17 × 3 when asked, and published six seconds after the script
was ready. That took 1m 26s and 53k tokens, 44k of them from cache, and twice more
1m 25s and 47k, then 1m 30s and 41k. Auto mode's reviewer blocked one loop each
time, whose pattern could never have matched, and let the next one and the publish
through.
Asked about its time, the model named the right end of its 24 hours, and had none
once the mode was off. A small function with its tests took 34s and 24k tokens,
and a `-p --continue` printed its answer and ended.

`tests/live_caching.rs` repeats the listing and a turn that sleeps
(`live_chatgpt_persistent_mode_is_listed_and_a_turn_in_it_sleeps`, ignored by
default).

## Testing

The parse, the three-state `can_persist` and its probe, what of a record's
instructions is told and that no file has them, the state's rules (what turns it
off, what carries it), the request body, the configs that drop it, the notes and
`told` over rewinds and compactions, the deadline of each turn and what renews,
replaces or ends it, the palette row, the footer in both views, the group's
clause, every way a sleep ends, what the model reads of a message it sends and
everything that shows one are unit-tested in their modules. Phase 226 drives the
real binary against a stub of the account's endpoints: a saved model learning
the mode from the listing, the row, the toast, the footer; each request's
effort, tools and notes, with nothing already sent ever changing; the model's
own instructions where the listing has them, waited for while it is slow, and
this app's where it fails; a deadline as each turn opens, a new one as it runs
on, and none once the mode is off or on a model that gives no time; the mode
turned off while its turn waits, and a run with no tools to work with; sleeps
ended by Ctrl+B, a message and Esc; a question from the middle of a turn, on
screen as a reply and answered there; the mode back after `--continue`, not in a
new session, another conversation resumed from there or one `/clear` starts, and
gone with a switch to a model that does not list it, while `config.json` never
had it; the mode kept on a model only the environment names, which the first
turn waits to hear of, on screen and with `-p`, and turned off there for good;
and a model picked from a list an older build kept, asked about at the pick, in
the mode and out of it, with a second one's instructions in the place of the
first one's.

## Known limitations (v1)

- Nothing limits a persistent turn but the user: Esc ends it, and `/usage`
  shows what is left of the plan. The **Max tool calls** setting, off by
  default, still applies.
- A model that answers in a reply with no call beside it still ends its turn,
  whatever it was watching. It is told what to do instead, and nothing more.
- What a message answers goes by what was on the screen when it was sent. One
  the user was already typing when a question came up counts as the answer to it,
  as it does to the reply a turn ends on.
- A question a turn ends on is no longer open once another turn has started by
  itself: a goal's next round, or one that a command in the background woke. The
  model reads the user's answer as ever, but auto mode's reviewer is shown it
  bare, and asks once more than it had to.
- Messages sent together before a question can be rewound one at a time. Back at
  the second of two, the note ahead of them still counts both, so the model takes
  what is written there instead for one from before the question, and asks again.
- A model told to use 24 hours is thorough with a small task as well, and that
  costs: nothing says how long a task is worth but what the user asks for.
- Turning the mode on mid-turn does not reach the turn already running.
- What waits for a turn to end waits as long as this one runs, and wakes no
  sleep: a message with a pasted picture, a `!` command, one queued with Tab
  (`docs/input/queue.md`). Esc ends the turn and starts the next of them.
- The machine has to stay awake. A sleep counts the time it runs, so on a
  laptop that suspends it picks up where it was.
- A turn that sleeps is a turn that runs: its status line goes on animating, for
  about 1.5% of one core, as under a long command.
- With a model that lacks the mode nothing says that another has it, but for the
  facts `/model` shows of the one highlighted.
