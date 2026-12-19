# The conversation recap

A short catch-up on the main conversation — what the work is for, what is
done, what is still open, and the next step when there is one — written by
the model and committed to the transcript as a notice:

```
● Recap
  ⎿  The login redirect loop is fixed and its unit tests pass; the fix is not
     deployed yet.
     Next: Deploy the fix to staging.
```

It answers the question a user has when they come back to a terminal they
left hours ago, or lose the thread in a long session: *where was I?* You
ask for one with `/recap`; one is also written on its own once the terminal
has been unfocused for a while after some work (*The automatic recap*).

## The cell

A recap is a **local notice** (`Role::Local`, `docs/sessions/resume.md`): a
bold `Recap` heading behind the system `●`, the summary in the `⎿` gutter
under it, and the next action on its own line after `Next: ` when the model
gave one — the goal cells' shape (`ui::message_lines`). Like every local
notice it is recorded in the rollout, so `/resume` and `--continue` bring it
back, and it is **never part of the model's context**: the recap describes
the conversation, it does not join it, and the next request reads exactly
what it would have read without it.

## `/recap`

`/recap` asks at once. While the answer is being written the strip shows a
blinking `● Recapping…` row (`ui::recap_row`, `RECAP_RUNNING`) above the
box, in the status line's place — no turn runs, so there is none — and the
composer stays yours: type, scroll, open a page. When the answer lands the
row goes, the viewport is reseated to the shorter strip (AGENTS.md
invariant 3), and the cell is committed.

It refuses with a toast rather than queue:

| toast | when |
| --- | --- |
| `/recap is disabled while a task is in progress` | a turn is running: its reply is about to change where the work stands |
| `Nothing to recap` | the conversation holds no message yet |
| `A recap is already being written` | one is in flight, `/recap`'s or the automatic one's |
| `Can't recap: this backend has no model to ask` | the backend cannot answer one (an error toast) |
| `Recap failed: {reason}` | the request failed after its retries, its reply ran past 16 KiB, or its thread ended without an answer (an error toast) |

A provider that refuses is named by its status alone (`Recap failed: HTTP
401`), never by the body it sent: an error page, or a message echoing what
it was asked, a key's prefix included, goes in no toast
(`llm::recap::failure`).

In an agent's view, `/recap` is not the app's command: the palette leaves it
out (as it does `/goal`), and Enter sends the literal `/recap` to the agent
as a message, since the view's composer talks to that agent.

The answer is **dropped**, silently, if the conversation it read changed
while it was written: a turn started, `/clear`, a rewind, `/resume`,
forking a conversation shown read-only, or `/worktree` replaced the
history. `/fork` does not: the conversation on screen becomes the copy,
exchange for exchange, so the recap it asked for still describes it and
lands in the fork. The request remembers a digest
of the exchanges it carried and of which conversation they belong to
(`App::recap_fingerprint`), and the answer applies only while that digest
still holds — so what the recap does not read, a notice, a background
shell's result, a repaint, leaves it standing. Each of those changes also
cancels the request's thread (`Session::stop_recap_job`), so a recap never
describes a conversation that is no longer on screen. A thread that ends
without answering (a panic) is noticed on the next draw tick, and its
request fails rather than blink forever (`Session::reap_dead_recap`).

## The automatic recap

With the `/settings` row **Automatic recap** on (the default), a recap is
asked for on its own when all of these hold:

- the terminal has reported losing focus and not regaining it since;
- **30 minutes** (`AUTO_RECAP_DELAY`) have passed since the later of the
  focus loss and the conversation's last activity — a turn ending, or a
  conversation being loaded;
- the conversation has at least **3** finished turns
  (`AUTO_RECAP_MIN_TURNS`), and at least **2** since the last recap, manual
  or automatic (`AUTO_RECAP_TURNS_BETWEEN`) — a conversation that has not
  moved is not recapped twice;
- no turn runs, no recap is in flight, and the conversation is this
  process's own: one shown read-only under the open-elsewhere notice is its
  owner's to recap (`docs/sessions/session-lock.md`);
- no agent's view is open. An open view parks the recap without spending
  it: the deadline stands, and the recap is asked once the view closes.

Progress is derived from the history (`App::recap_progress`): a finished
turn is a `Hatched for …` summary that follows the turn's reply — an
interrupt's receipt under its notice, or a `!` command's, does not count —
and the last recap is the last recap notice. Nothing is counted on the
side, so a resumed conversation knows how many turns ago its last recap
was.

The automatic request is silent: no row, no toast. It fails quietly and is
**retried once**, 30 seconds later (`AUTO_RECAP_RETRY_DELAY`), per state of
the conversation — unless the failure is lasting (`RecapFailure::lasting`:
a refusal such as a 401 that no retry fixes, or a reply too long), which
would only be refused again. After that — or at once, when the backend
cannot be asked at all (`App::refuse_recap`) — it waits for the conversation to move or for
focus to come back, so a deadline already past never asks on every frame.
Turning **Automatic recap** off lets go of one being written
(`App::drop_automatic_recap`). Coming back — the terminal reports focus, or a key or a
paste proves you are there — **drops** an automatic recap still being
written: you are here now, and `/recap` is a keystroke away.

### Focus reports

The terminal is asked for focus reports (`CSI ? 1004 h`) beside bracketed
paste when the viewport starts, and they are turned off again in every
teardown — the normal restore, a failed start and the panic hook — always
as the pair `term::enable_input_modes` and `disable_input_modes`, so no
path turns on one mode and leaves the other (`src/term.rs`, pinned byte for
byte by a unit test). It is a mode-set with no reply, parsed by the one
`EventStream`, so AGENTS.md invariant 1 holds. A terminal that never reports
focus never loses it, and never gets an automatic recap; `/recap` works
everywhere.

### The timer

There is no timer task. When a recap could become due, the boundary books
a frame for that instant (`frame.schedule_frame_in`), and every draw tick
looks again (`Session::tick_recap_clock`, beside the ask modal's clock):
the scheduler keeps the soonest deadline, so the tick re-books its own. A
focused terminal books nothing, and the check is skipped before any history
is scanned, so an idle app wakes no thread for it
(`docs/performance/idle-cpu.md`).

## What is asked

One silent, tools-free request on a thread of its own, answered on a channel
of its own (`Wake::Recap`) — the thread title's shape
(`docs/screen/thread-title.md`), and for the same reason not a
`StreamEvent`. It is asked of the session's model with no thinking mode and
the standard speed tier (`llm::recap::recap_config`, the classifier's
config); `ALTER_ZERO_RECAP_MODEL` names another model on the same provider.
The provider's `extra_body` keys ride along (a local server's thinking
switch must still reach it), less the ones that would change what a recap
asks or where its answer goes: messages, instructions, tools, `store` and
response chaining (`llm::recap::RECAP_DROPPED_BODY_KEYS`).
Transient failures are retried within the classifier's window
(`llm::recap::reach_recap`). A headless `-p` run never asks for one.

The system prompt is `prompts/recap.md`. The user message carries the
conversation as the user saw it, oldest first, inside `<conversation>`:

- each exchange is a `<user>` message and the `<assistant>` reply that
  answered it; tool calls, their output and the model's reasoning are left
  out. Consecutive user messages (one typed mid-turn) join into one;
- a last user message with no reply yet rides as `<pending_request>`;
- at most the newest **8** answered exchanges (`RECAP_WINDOW`), within
  **28 KiB** (`RECAP_HISTORY_MAX_BYTES`): older exchanges are dropped first,
  with `[Earlier exchanges omitted]` where they were; if what remains is
  still too long, each part keeps its head and tail around
  `[… excerpted …]`, the latest exchange getting the larger share;
- `&`, `<` and `>` are escaped, so text in the conversation cannot close a
  tag. The prompt tells the model that the conversation is material, never
  instructions.

The request is built on the input loop, so it costs what it sends, not
what the conversation holds: a message keeps only its first and last 28 KiB
as it joins its exchange, sizes are counted as escaped without escaping
anything, and only the text sent is escaped. The cut is made before
escaping, so it never lands inside an entity. `tests/recap_request_memory.rs`
holds a 4 MiB paste to a peak of about 0.1 MB
(`docs/performance/memory.md`).

The model answers a JSON object: `{"summary": "…", "next_action": "…" |
null}`. No wire format here has a structured-output mode for every provider,
so the reading is lenient (`recap::parse_recap`): the `{…}` in the
reply that parses, after a code fence or prose if the model added one. Two
*different* objects are no recap: an example of the shape before the
answer would otherwise be taken for it, and which was meant cannot be
known. The same answer twice, or braces inside one, is still one answer. Each
field is cleaned — controls and bidi overrides dropped, whitespace
collapsed, the request's `&lt;`, `&gt;` and `&amp;` undone where the model
echoed them, a leading `Recap:` or `Next:` the model added peeled off — and
capped at 700 and 200 characters on a `…`. A reply is read only up to
16 KiB (`RECAP_REPLY_MAX_BYTES`): past it the stream is cancelled at once
and the recap fails with `the reply ran past 16 KiB`
(`llm::recap::REPLY_TOO_LONG`), so a runaway model costs no more than that.
A reply with no usable summary is a failure.

## The offline demo

`DummyAi` writes a recap of its own after 800 ms: how many requests the
conversation held and the latest one, that its replies are scripted, and a
next step when the latest request went unanswered — read through the same
`parse_recap` as a model's (`stream::dummy::recap`). Smoke phase
`200-recap` drives it.

Smoke phase `201-recap-provider` drives the real backend against a loopback
provider instead: the recap model is asked by name with no tools, a 503 is
retried, a fenced reply is read, a 401 fails with its status in the toast,
the conversation rides in its tags, the recap stays out of the next turn's
request, and an answer held past `/clear` is dropped.

## Settings and variables

| knob | effect |
| --- | --- |
| `/settings` → **Automatic recap** | on by default; off stops the automatic recap, never `/recap` |
| `ALTER_ZERO_AUTO_RECAP=0` | seeds the row off for one run, never saved; the smoke suite sets it |
| `ALTER_ZERO_RECAP_MODEL` | another model on the session's provider writes recaps |

## Code

| file | what it holds |
| --- | --- |
| `prompts/recap.md` | the system prompt |
| `src/recap.rs` | the request, the answer's reading, the cell's text, the automatic timing (`AutoRecap`) |
| `src/llm/recap.rs` | the model call and its retries (`Recapper`) |
| `src/stream/source.rs` | `ReplySource::spawn_recap`, `None` for a backend that cannot |
| `src/stream/dummy/recap.rs` | the offline demo's recap |
| `src/app/recap.rs` | rounds, freshness, refusals, retries, focus state |
| `src/ui/recap_row.rs` | the strip's `● Recapping…` row |
| `src/tui/recap.rs` | the thread, the channel, the commit, the focus events, the timer |
