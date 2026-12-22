# `/recap` — where the conversation stands

A few sentences from the model saying where the conversation is: what the
work is for, what is done, what still stands in the way, and the next step
when there is one. `/recap` writes one at any time. The app also writes one
by itself once you have been away for a while, so that it is waiting when you
come back.

```
● Recap
  ⎿  You are moving the settings page to the new API. Reading is done and its
     tests pass; saving still goes through the old endpoint, and nothing is
     committed yet.
     Next: Decide whether unsaved drafts should survive the move
```

It is a note to you, not a turn. The model never reads it back, it changes no
context, and it is not `/compact` (`docs/context/compact.md`), which writes a
summary for the model and swaps the context for it.

## Asking for one

`/recap` runs between turns. While it is being written the strip above the box
says so, its bullet blinking like a running call's:

```
● Recapping the conversation… (esc to cancel)
```

The composer stays yours. Esc cancels the recap and leaves the draft alone.
Sending a message, or anything else that starts a turn, cancels it too: a
recap describes the conversation as it was asked about, and one that landed
under a new message would be about something else. So does whatever takes that
conversation off the screen, `/clear`, `/resume` and a rewind.

It is refused with a toast (`docs/screen/toast.md`) when it has nothing to
work on:

| When | Toast |
| --- | --- |
| a turn is running | `/recap is disabled while a task is in progress` |
| the conversation holds no message | `Nothing to recap` |
| one is already being written | `A recap is already being written` |
| an agent's session is on screen | `/recap works in the main conversation` |

A request that fails says why in an error toast, `Recap failed: {reason}`.

## While you are away

The app writes one unasked when all of this holds:

- **you have been away for the Auto recap time**, 30 minutes unless
  `/settings` says otherwise (`docs/config/settings.md`);
- **no turn is running**, and nothing is about to start one: no background
  agent at work, none with a result still to hand over;
- **there is something to come back to**: at least three turns, and at least
  two since the last recap. A turn counts by the receipt it leaves (`Hatched
  for 12s`): an interrupted one has it, a failed one does not. Whoever comes
  back to the same conversation twice does not get the same recap twice.

It is silent. Nothing shows while it is written, and a failure says nothing:
nobody asked. It gets one try per absence. A key pressed while it is on its
way cancels it, since you are back and busy with something. The terminal only
gaining focus does not: that is the moment the recap is for, and it may still
land while you read the screen.

The session file is no newer for it. `--continue`, `/resume` and `/worktree`
tell the newest conversation by the file's time
(`docs/sessions/resume.md`), and the conversation you left open in one
terminal must not pass the one you went to work in at another. So the write
puts the time back where you left it (`SessionRecorder::sync_unasked`). One
you asked for moves it, as anything you do there does.

### What counts as away

The wait starts over whenever you are known to be here: a key, a paste, the
terminal gaining focus. It also starts over when a turn ends, so 30 minutes
always means 30 minutes of nothing happening, never the tail of a long turn.

A terminal that reports its focus says more than the keyboard does. While it
has focus you are there, reading, and the wait does not run at all; it starts
when you switch away. Many terminals never say (tmux passes focus on only
with `focus-events on`, which is off by default), and nothing is known until
the first change. Then the keyboard decides alone: the wait runs from the last
key.

`AwayClock` (`src/recap.rs`) holds that and nothing else: what the terminal
last said, whether a turn was running, and when the wait began. It keeps the
beginning and not the end, so changing the setting mid-wait applies to the
wait under way. A `/worktree` switch hands it to the next session
(`docs/sessions/worktree.md`), which the terminal would not tell that you are
still there. The machine's own sleep does not count, because the clock stops
with it: close the lid, come back tomorrow, and `/recap` is there.

### Turning it off

**Auto recap** in `/settings` goes `5m`, `10m`, `30m`, `1h`, `never`;
`ALTER_ZERO_AUTO_RECAP_SECS` seeds it for one run, `0` meaning never. `/recap`
works whatever it says. A headless `-p` run has nobody to come back to and
never writes one.

## What is asked

One request of its own, off to the side of the conversation, shaped like the
thread title's (`docs/screen/thread-title.md`):

- **The session's own model.** The recap has to understand the work to say
  what matters in it, and the model that did the work is the one the user
  chose for that. There is no override.
- **At the model's default thinking level.** The request names no thinking
  mode and the provider applies its own default
  (`classifier::verdict_config`). The session's mode would be wrong both ways.
  At `max`, sixty words would cost minutes and thousands of tokens. Off is
  worse than unset: some models refuse a request that disables their
  reasoning, and the measured ones answered the classifier worse without it
  (`docs/tools/permissions.md`). On Cloud Code the level is part of the
  model's id, so the session's stays.
- **At standard speed**, whatever `/fast` says. Nobody is waiting on a
  priority tier's seconds here.
- **With no tools**, and the answer drained silently.
- **Retried** on the session's **Error retry** budget for a failure asking
  again can fix, inside the classifier's 30-second window, and never for a
  host that can't be reached (`llm::side_call`).

On GitHub Copilot the round's initiator decides what is billed
(`docs/providers/copilot.md`). A recap you asked for is yours, as `/compact`
is. One the app wrote while you were away is the app's own
(`OpenAiClient::as_side_request`).

### What it reads

What was said, and no more: your messages, the replies, and the red notices
between them, because a turn that failed or was interrupted is often the very
thing to report. No tool calls, tool output, thinking or reminders. The
replies already say what came of those, and the output is where the size is.

The request is built from `history`, newest first, until it is full:

- the last **8 answered exchanges**, and any newer message still unanswered;
- at most **2 KiB** of a message, **4 KiB** of the replies to it, **512
  bytes** of a notice, which counts as one of them. The newest reply of an
  exchange takes that room first, since it is the one that says how the
  exchange ended. A longer text keeps its beginning and its end around a
  `[…]`;
- at most **32 KiB** in all, tags and escapes counted, about 8k tokens. What
  doesn't fit is left out from the oldest end, and the request says that
  something was.

Beside it go the conversation's title, which still names the work when the
messages that started it are out of the window, and its `/goal` with where
that stands.

So a recap costs the same on the third turn and the three hundredth. The
alternative, sending the whole context to reuse its prompt cache, is only
cheap while that cache is warm, and after half an hour away it is not.

`&`, `<` and `>` are escaped, so a message can't close its own tag and write
the request's structure after it. A stored secret is already its placeholder
by the time it is in `history` (`docs/slash-commands/secrets.md`).

### What comes back

`prompts/recap.md` asks for one JSON object:

```json
{"summary": "…", "next_step": "…"}
```

`next_step` is `null` unless the conversation holds one: a question you still
have to answer, a step already agreed on, the known way past what is blocking
the work. The prompt spends most of its words on what goes wrong in a
summary: presenting something proposed as done, dropping "not tested yet",
or losing the morning's work to the last small request.

`parse_recap` reads the first such object anywhere in the reply, past a code
fence or a printed thought, with raw line breaks inside its strings allowed
because small models write them. Each text becomes one plain line, cut at 700
and 200 characters. A reply without the object is a failure, never a recap:
it is as likely to be a refusal.

## The cell

A recap is recorded as a display-only message (`Role::Local`), like the
`/goal` notices: a bold heading and its text under the `⎿` gutter. That gives
it everything it needs with no new record type. It repaints on a resize, shows
in Ctrl+O and `/export`, is saved to the session file and comes back on
`/resume`, while `context::context_messages` leaves it out and the session's
preview, title and `/copy` don't see it. A build that doesn't know the role
skips the line.

`recap::is_recap` tells one from the other notices by its heading. That is
how the two-turn rule counts, so it still holds after a `/resume`.

It lands between turns or not at all. A message right after a submission
would break the interrupt's undo, which expects your message to be the last
item (`App::interrupt_turn`). With an agent's session open, or a page tall
enough to flow into scrollback, the cell waits in `history` and shows when you
are back in the conversation.

## What it costs

- **Memory: nothing until one is asked for.** No worker, channel or client is
  created at startup. The request's client is built when it is asked, on the
  HTTP pool every request shares, and its answer comes back on a one-shot
  channel that goes with the job. The request text is built once, within its
  32 KiB, borrowing from `history` as it goes and cutting a message before it
  escapes it. What stays resident is the `AwayClock` and two empty `Option`s.
  Measured on x86_64 Linux, the private memory of a `dist` session at rest is
  what it was without the feature, 1.2 MB, and thirty recaps in a row on a
  resumed 3,000-exchange conversation left 0.3 MB behind, half of that with
  the first.
- **Idle CPU: one timer**, and only while a wait is running
  (`docs/performance/idle-cpu.md`). It is an arm of the loop's own `select!`,
  not a frame, so it draws nothing when it fires. The rules that need the
  history are read once, then.
- **Tokens**: about 8k in at the most, and a short answer after whatever the
  model thinks. Its usage joins the **Since launch** row of `/context`
  (`docs/context/context-usage.md`), and not the context gauge: the request
  is not the conversation's.

## Focus reporting

The terminal is asked to report its focus (`CSI ? 1004 h`) with bracketed
paste in `term::init`, and told to stop with it: on the way out, when `init`
fails, and in the panic hook. A quit also says so before anything else it does
(`InlineViewport::stop_focus_reports`). Nothing reads the terminal once the
loop has ended, a `SessionEnd` hook can hold the quit for two seconds, and the
report of the window you switched to meanwhile would be typed into the shell.
Only a killed process leaves the reports on, with the terminal's other modes.

The events arrive on the one stdin reader (AGENTS.md invariant 1) and reach
nothing but the clock: they are not keys and no page sees them. A headless run
never asks. The Windows console reports focus without being asked.

## The code

| Where | What |
| --- | --- |
| `src/recap.rs` | the request, the answer's parse, the cell's text, when one is due, `AwayClock` |
| `prompts/recap.md` | the system prompt |
| `src/llm/recap.rs`, `src/llm/side_call.rs` | the request's client, and the retry loop it shares with the thread title |
| `src/stream/source.rs` | `ReplySource::spawn_recap`, the backend's seam |
| `src/app/recap.rs` | the recap being written, whom it is for, whether it still stands |
| `src/ui/recap_row.rs` | the strip's row |
| `src/tui/recap.rs` | the job, the clock's readings, the commit |
| `src/stream/dummy/recap.rs` | the offline demo's |

The job lives in the boundary and the state in `App`. Rather than cancel at
every place that could make a recap stale, the loop's bottom asks
`App::recap_stands` after each event: same conversation (`history_epoch`), no
turn running. One that no longer stands is cancelled and its thread left to
finish by itself, as an interrupted turn's is. Its channel goes with it, so a
late answer has nowhere to arrive.

## The offline demo

`DummyAi` writes one from the request it is given, after a short pause, and
the answer goes through the real parse. `/recap` works with no provider, and
the smoke phases drive it. It names the newest message and says that it has no
model to say what came of it, and vouches for nothing else: signed out of its
provider, a conversation a real model worked in is the demo's to answer too.

## Testing

`cargo test --lib recap` covers the request's bounds and escapes, the parse,
the rules for an automatic one, the clock, the command and its refusals, the
model call with its retries, the settings row, the strip row and its blink.

Two smoke phases drive the app. `scripts/smoke.sh 205` asks for one: written,
cancelled, overtaken by a message, left out of the context and resumed; then
against a stand-in provider, for what the real request carries, what it is
billed as, and how a failure reads with somebody there and with nobody.
`scripts/smoke.sh 206` goes away: none before the third turn, one per absence
with the session file no newer for it, none at a terminal that has the focus,
even past a `/worktree` switch, one that waits under a page too tall for its
terminal, and a quit that turns the focus reports off first.
`cargo test --bin alter-zero recorder` pins the file's time, and
`cargo test --test recap_memory` what building a request over 2 MiB messages
may hold.
