# `/recap` — where the work stands

Date: 2026-12-22

A few sentences the model writes about the conversation, for a user coming
back to it: what they were trying to do, what is finished, what still stands
in the way, and the next step when the conversation names one.

```
● Recap · 4s
  ⎿  You are moving the login flow to OAuth. The callback route and the token refresh are written and their
     unit tests pass, but nothing has run against the real provider yet.
     Next: Decide whether existing sessions are signed out when this ships.
```

The title on the input box's rule says what a conversation is *about*
(`docs/screen/thread-title.md`). This says how far it got, which otherwise
takes scrolling back through the last hour's replies to work out.

A recap is written for the user, never for the model. It joins the transcript
and the session file, and nothing the model is sent changes by it. That is the
difference from `/compact`, whose summary is written for the model and takes
the conversation's place in its context (`docs/context/compact.md`).

## When one is written

### On `/recap`

`/recap` asks for one at once, however short the conversation is. The strip
shows that it is being written and for how long it has been, and the composer
stays free meanwhile:

```
● Recapping… (1s)

──────────────────────────────────────────────────
❯ a draft typed while it is written
```

| `/recap` says no | because |
| --- | --- |
| `/recap is disabled while a task is in progress` | what it would tell is still being written |
| `A recap is already being written` | one at a time |
| `Nothing to recap` | the user has said nothing to the agent yet |
| `/recap works in the main conversation` | an agent's session view is open: a recap tells the main conversation and lands there |

What the user does next always wins over a recap being written. **Esc** lets
go of it, in the place in Esc's order where it would interrupt a turn
(`docs/input/interrupt.md`): after it has closed an open band or an empty
shell mode, and before it primes the Esc-Esc rewind or quits, so the Esc that
stops a recap does neither as well. The row is only its name and its clock, so
it is the `?` list that says `esc to interrupt` meanwhile. `/clear`,
`/archive`, `/resume` and a rewind let go of it too, whose conversation is
another one, and so do `/worktree` and `/cd`, whose session is. Nothing is
recorded, and nothing is said about one let go of like this.

Whatever starts stops one as well, since it would tell a conversation that has
moved on: a message, a `!` command, `/compact`, and a turn that starts by
itself, as when a background agent finishes. Its user asked for it a moment
ago and may have done nothing since, so a toast says what became of it:
`Recap stopped: the conversation has moved on` (`App::overtake_recap`). A
notice the same step raised stands instead, such as a secret kept from the
agent: there is room for one, and that one says more.

A `/recap` that fails says why in a red toast, `Recap failed: {reason}`, with
the reasons under *What is asked*.

### On its own

Five minutes after the user leaves (`DEFAULT_AUTO_RECAP`), or as long as
**Auto recap** in `/settings` says, the conversation is recapped unasked, so
the recap is there when they come back. All of this has to hold for the whole
wait:

- the user is **away**, as the next section has it (`recap::AwayTimer`);
- **nothing is left to happen**: no turn runs and no subagent is still
  working, whose end would start one; the conversation is not another
  terminal's, shown read-only (`docs/sessions/session-lock.md`), and no
  startup review waits for an answer. A background shell does not count: a
  dev server runs for as long as the session does, and would hold every
  recap off;
- the conversation has **moved on** (`recap::worth_recapping`): it has at
  least three finished turns, and two of them since its last recap, whoever
  asked for that one. A turn that failed or that the user stopped is not a
  finished one. A shorter conversation is read in a glance, and stepping away
  twice over the same work would say the same thing twice;
- **Auto recap** is not `never` (`App::recap_wait` holds these last three).

The wait starts when the last of these becomes true, so a turn that finishes
an hour after the user left is recapped five minutes after it finished. It is
measured on the monotonic clock, which stands still while Linux or macOS
sleeps, so a closed laptop has the rest of its wait left when it wakes.

This one shows nothing until it lands: no row in the strip, no toast. A key
lets go of one being written, since its user is at work in the conversation
it would tell. The focus coming back does not: they came back to find out
where they were, and it is about to say so. Switching past the window on the
way to another one would otherwise throw it away and pay for a second.

A failure is silent as well. Where another try can help it gets one, 30
seconds later: a dropped connection may be back by then, a busy provider free,
and a model that answered without a recap may answer with one. A sign-in that
was refused gets one too, since the app drops the refused token and takes a
new one for the next request (`docs/providers/xai.md`). A pasted key that was
refused, or an answer that ran too long, would only fail again
(`recap::NoRecap`). After that nothing is asked until the user has been back
or another turn has run.

An answer still being written after **10 minutes** is hung up on, and not asked
for again (`RECAP_UNASKED_LIMIT` in `src/llm/recap.rs`). A slow machine that
runs its own model needs minutes for one. A model caught in a loop would keep
that machine busy for hours, with nobody there to press Esc. The time is looked
at as the answer arrives, so a server that only keeps the line open is still
waited for, which costs nothing. A `/recap` has no such limit, since its user
sees the row and can press Esc.

### Knowing that the user left

The wait runs from whichever came last of a key, the end of a turn and the
terminal losing its focus:

| what the terminal says of its focus | the wait |
| --- | --- |
| it has it | none runs, however long nothing is typed: somebody may be reading |
| it lost it | runs from then |
| nothing | runs from the last key |

**Many terminals never say.** tmux is the usual one: it passes the reports on
only with `set -g focus-events on`, which is off by default and which an
attached client takes up when it attaches again. There the last key is all
there is to go by, so whoever reads for five minutes without touching one is
recapped as well. That is one small request, where believing them present
would leave everyone in tmux without a recap. A terminal that has said
nothing yet is taken the same way until it does.

Where it does say, `term::init` has turned on **focus reports**
(`EnableFocusChange`, DEC mode 1004) beside bracketed paste, and the terminal
sends `ESC [ O` as its window or tab loses the focus and `ESC [ I` as it gets
it back. They arrive through the one stdin reader as crossterm's `FocusLost`
and `FocusGained` (AGENTS.md invariant 1), and `restore`, the panic hook and a
failed start turn the mode off again, so a shell never inherits a terminal
that reports its focus. `-p` never turns it on.

A quit turns it off before anything else it does
(`InlineViewport::stop_focus_reports`). Nothing reads the terminal from there
on, and a `SessionEnd` hook can hold the quit for two seconds: the report of a
window switched to meanwhile would be typed into the shell.

- **A key starts the wait over** (`Session::note_user_activity`), as a paste
  does, whatever the terminal last said: some say that they lost the focus and
  never that they got it back.
- **The same absence can be reported twice**, and the wait runs on from the
  first.
- **Native Windows** reports the focus through the console API without being
  asked, so it needs no mode (`docs/architecture/windows.md`).
- **An Esc on the way out** can be read in one piece with the report behind
  it, `ESC ESC [ O`. crossterm made that an Esc and a typed `[O`; the vendored
  copy reads both events (`vendor/README.md`).
- **`/worktree` and `/cd` hand the timer on**, with what the terminal has said
  (`AwayTimer::handed_on`). It says that it lost the focus once, and the
  session that takes over in the other directory would never hear of it
  (`docs/sessions/worktree.md`). A checkout that outlasts the wait has a recap
  being written when the switch comes. That one ends with the session that
  asked for it, and the next session waits for its own.

## What is asked

One tools-free `[system, user]` request, streamed and drained silently. It is
the thread title's and auto mode's verdicts' shape, over the same five wire
formats (`OpenAiClient::stream_chat`).

**The session's own model, at its default thinking level.** The config is the
classifier's (`classifier::verdict_config` through
`llm::recap::conversation_config`, a prompt suggestion's too):

- the provider and the model the conversation runs on. A title needs only a
  cheap model, and `ALTER_ZERO_THREAD_TITLE_MODEL` names one; a recap weighs
  the work itself, and the model that did it is the one to say where it
  stands, so no variable names another;
- **no thinking level**, which is the model's own default. Whatever `/effort`
  is set to buys hard work, and sixty words are not hard work. On the wire
  that spells the level in the model id, the id is still the one the
  session's requests name;
- **thinking switched off stays off.** Not told so, a model that thinks by
  default would think all the same, and a local one can take minutes over it
  (`docs/providers/ollama.md`). Some models refuse to be told, so the request
  says it only where the session's own turns do. A provider's setting that has
  the model think whatever it is told does so in a recap as in a turn;
- the **standard speed tier**, since a priority tier bills more for an answer
  nobody is timing;
- the **provider's own settings**, less what is for the turns alone
  (`llm::recap::leave_to_the_turns`). The rest goes along, since a gateway may
  turn down a request without it (`docs/providers/user-providers.md`). What
  stays behind:
  - its **tools and its web search**. A recap is given all that it tells, and a
    search for it would hand the conversation's words to a search engine. They
    are told by their names, which covers what OpenRouter, Venice, NanoGPT,
    xAI, Qwen, Azure and Open WebUI call theirs. A model that searches by
    itself, such as an `:online` one, still does: it is the one the user
    picked;
  - **`store`** and **`background`**, which would leave it on the provider's
    servers among the turns kept there. The `metadata` they are filed under
    goes with it, since OpenAI turns down a request that has only that;
  - **other words in the place of what is asked**, under any wire's name for it
    (`messages`, `instructions`, …): a setting goes over the request's own
    field;
  - **what the provider would put before it**: a `prompt` kept there, or a
    `conversation`, however it is named (`previous_response_id`,
    `cached_content`, …). OpenAI would add the recap to that one too.

  A search or a `store` switched **off** stays off, since an account may have
  one on by default.

**The conversation's newest exchanges, and no more than 32 KiB** with the
system prompt (`RECAP_PROMPT_MAX_BYTES`), whatever the conversation has grown
to. An exchange is what the user said and what the agent answered, with what it
asked them on the way. The request carries the newest eight, and a newer message
with no answer to it rides along (`RecapRequest::new`). The excerpt is
`recap::Conversation`, which the message suggested after a turn is asked with as
well, in a smaller frame
(`docs/input/prompt-suggestion.md`):

```
<conversation>
[Earlier exchanges left out. The conversation's title: Port the parser to the new lexer]
<goal status="usage limited">
Move every parser to the new lexer and delete the old one
</goal>
<user>
now its tests
</user>
<agent>
Ported. All 41 of them pass.
</agent>
<user>
and the error messages
</user>
<agent>
Rewriting them against the new spans.
</agent>
[Stopped by the user before it was done]
<user>
keep the old wording
</user>
[Failed before it was done: HTTP 429: usage limit reached]
</conversation>

Answer with the JSON object alone, in the language the user writes in.
```

- Only what was **said** is read: messages and replies, those the agent sent
  from the middle of a turn among them (`docs/llm/persistent-mode.md` *Telling
  the user*), a goal's objective each time one is set or edited, and the
  questions below. Tool calls and
  their output, thoughts, notices and `!` commands stay out. They are long, and
  the reply already says what came of them; the prompt tells the model they
  exist.
- **What the agent asked the user** as it worked, with what they said to each,
  is the one call told as such (`docs/tools/ask.md`), since both sides of it were
  said. Left out, a user who had picked three jobs to do was told after the
  first that nothing was left open. It stands in the exchange it was asked in,
  between the message and the reply, as its cell shows it, and under that the
  notes the user typed, which the cell leaves out (`ask::told_questions`):

  ```
  <questions>
  User answered Alter Zero's questions:
  · Which format? → CSV
  · Where? → Toolbar
  The user's note on "Which format?": JSON as well later
  </questions>
  ```

  A note says whose it is and names its question. Written under the answer as
  `Notes: …`, a small model passed that one over nearly every time.

  One they declined, wanted to talk about or let time out is told with its
  options, and a call that reached nobody is not. A question takes no place
  among the eight exchanges, so an agent that interviews its user keeps the
  message that says what for; past its share of the room the oldest go first.
  An MCP server's question stays out, since its answer is the server's alone
  (`docs/extensions/mcp-elicitation.md`).
- **How a turn ended** is said where its last words don't say it (`Ending`).
  One the user stopped, or an error ended, reads as though the work went on,
  or were done, and a recap would tell it that way. One that finished without
  a word reads as though it were still to be answered.
- **Why a turn failed** goes with it, since an expired key or a spent limit is
  what stands in the way and no reply says so: the red line the user was
  shown, on one line and cut at 200 characters. A picture that would not
  paste leaves such a line too and ends no turn (`clipboard::PASTE_FAILED`).
- **A red line past the turn's receipt** is another turn's only where one
  started by itself in between (`starts_a_turn`): a command or an agent ended
  in the background, or a goal went on with its next turn. That one belongs to
  the exchange that set it going, and its failure is told there. Any other is
  a `/compact`'s or a prompt's that a hook refused, and says nothing of the
  work, whatever notes were left beside it.
- **The goal** leads, when the conversation has one
  (`docs/slash-commands/goal.md`), with how it stands: the message that set it
  may be long out of the window, and nothing said since tells that it was
  paused. It is cut at 2 KiB. A finished one stays the conversation's until it
  is cleared or replaced, so the system prompt says that the user may have
  moved on from it.
- Where the beginning is left out, the conversation's **title** stands in for
  it (`docs/screen/thread-title.md`), so a recap of the last small steps can
  still say what they were steps of. It is the title the session file records,
  whether or not **Thread title** shows it.
- A reply recorded in pieces around its tool calls is one answer, and messages
  sent in a row are one request. A message sent while the agent worked opens
  an exchange of its own once the agent had said something, so each is told in
  the order it was said. So does one sent after a turn that ended without a
  word: run together, "add tests", stopped at once, would read as answered by
  the reply to "first fix the lint".
- The budget is **shared fairly** (`fair_cap`): short texts stay whole and the
  long ones are cut to one length, in their middle, around `[… cut …]`. A
  pasted log cannot push the rest of the conversation out, and how a message
  opens and how it ends both survive. The goal and the reasons are told first
  and the messages share what they leave.
- `&`, `<` and `>` are escaped, so nothing said can close its own tag and
  write the prompt's structure.
- After a `/compact` the request still reads the messages themselves, which
  the history keeps. A secret the user typed is in it as its placeholder, as
  it is in every request (`docs/slash-commands/secrets.md`).

The system prompt is `prompts/recap.md` (`RECAP_SYSTEM_PROMPT`). It asks for
40 to 60 words in the user's own language, for the whole task rather than its
last step, for what is proposed, written, tested and released to be kept
apart, for every open caveat to be kept, and for a next step only when the
conversation names one. It gives no example: models of 1.5 and 4 billion
parameters took one for the answer, and put its next step, about somebody's
sign-in, under a recap of a search box. The answer's form is there with nothing
filled in, because without it the smaller one mostly answered in prose.

**The answer** is `{"summary": "…", "next_action": "…"}`, `next_action` null
when there is none. `parse_recap` reads its form leniently, and not its
content:

- a code fence or a preamble around the object is passed over, and of several
  the last that says something counts, since a model that drafts its answer
  gives the one it means at the end;
- an object inside that one is a part of it, and no answer of its own;
- a line break or a tab written raw inside a text is a space. It makes the
  object no JSON, and small models write them all the same;
- a double quote left bare inside a text belongs to it. It makes the object no
  JSON either, and half the recaps of a turn that wrote `greet(name="world")`
  had one, whatever the prompt said against it. Such a quote ends a text only
  before what may follow one in an object, so a text that lists `"a", "b"`
  still can't be read (`thread_title::json_objects`);
- a next action that is no text, or that only spells out there is none
  (`"null"`, `"None."`, `"N/A"`), is none;
- a label of the model's own before either text, `Recap:` or `Next step:`, is
  dropped, since the cell writes its own;
- a reply with no such object is no recap, even a line that reads like one,
  because a refusal must never be shown as where the work stands.

Each text is cleaned to one plain line as a title is, with control characters
and bidi overrides dropped, and cut at 700 and 200 characters.

**Failures.** A failed request is asked again on the session's **Error retry**
budget, by the classifier's rule (`classifier::request_with_retries`): only a
failure asking again can fix, only within its 30 seconds, and never a host
that cannot be reached. An answer past 128 KiB is hung up on
(`RECAP_ANSWER_MAX_BYTES`), counting what the model thinks and a tool call
nobody offered it, so one caught in a loop is neither paid for nor held in
memory. A refusal is hung up on after 4 KiB, as any request's is
(`docs/llm/unfinished-replies.md`). There is no repair turn: whoever wants a
recap asks for another.

The reason is for a toast, which has one line:

| `Recap failed: …` | when |
| --- | --- |
| `HTTP 402: Insufficient credits` | the provider turned the request down. Its own sentence, out of the JSON it came in, or that JSON where its shape is not known; the status alone where the body is a web page or empty |
| `the answer ran too long` | it reached the provider's output limit, or the 128 KiB above |
| `the answer filled the model's context window` | what the model wrote found no more room behind the conversation |
| `the provider's content filter stopped the reply` | as it says |
| `the model declined this request` | as it says, and why where the provider does |
| `the model gave no recap` | the answer ended as it should and holds none |
| anything else | the request's own error, as a turn would show it |

An answer that was cut after its recap was whole is a recap like any other,
whether the provider cut it or the app did: small models write the object and
then run on. One that was filtered, or that the model broke off declining, is
none however much of it came, since its provider took it back. Neither is asked
for again.

**The bill.** A recap is a small request of its own. GitHub Copilot counts a
`/recap` as the user's, as it does a `/compact`, since they typed it. One
nobody asked for is the app's own idea: it goes as a side request
(`OpenAiClient::as_side_request`) and costs no premium request
(`docs/providers/copilot.md`). Once it is answered, with a recap or without
one, either counts in the **Since launch** row of `/context` and nowhere else
(`App::record_side_usage`): the request is not the conversation's, so the last
request, the footer's gauge and the turn's own count are what they were. One
let go of before that never says what it cost, as a turn stopped before its
answer does not.

## Where it goes

The answer lands as a `HistoryItem::Recap` at the end of the history, stamped
like every item, if it still stands (`App::apply_recap`): it answers the
newest request, in the conversation it was asked about, and one nobody asked
for is still wanted. `App` holds the round and the history epoch that decide
it, as it does for a title.

- **The cell** is the goal cell's (`ui::recap_lines`): the accent `●` and a
  bold heading over a body in the `⎿` gutter. How long it took follows the
  heading, dim, as it does on the `/compact` marker (*How long it took*). Its
  words are dim and italic as a thought's are, so it reads as an aside on the
  conversation and not as a reply. The next step has rows of its own behind
  `Next:`, the one word that stands out, bold and in the accent. A recap that
  lands under Ctrl+O, Ctrl+D or an agent's session view waits with the other
  commits and is there on the way back (AGENTS.md invariant 4).
- **The session file** holds it, and how long it took, as a `recap` record
  (`docs/sessions/resume.md`), so `--continue`, `--resume`, `/resume` and
  `/fork` bring it back in its place, and a build from before it skips the
  line. A rewind past it drops it with the turns after it.
- **The file's time** stays as it was for a recap nobody asked for
  (`SessionRecorder::sync_unasked`). It says when the conversation was last
  used, and `--continue` takes the newest: a conversation left open would
  otherwise come back ahead of the one its user had gone to work in.
- **The model never reads one** (`context::context_messages` skips it): the
  requests with a recap in the history are the requests without it, byte for
  byte, so the cached prefix holds (`docs/llm/prompt-caching.md`). The next
  recap does not read it either.
- `/export` and Ctrl+O show it, `/copy` still copies the agent's last reply,
  and `-p` neither writes one nor reports a resumed conversation's.

### How long it took

```
● Recapping… (3s)

● Recap · 4s
  ⎿  The parser is finished and its tests pass.
```

A slow model takes a while over one, and a row that never moves but for its
bullet reads as stuck. So the row counts the seconds, and the cell in its place
keeps the last of them, as `Thinking…` settles into `Thought for 5s`.

- **One clock says both.** It runs from the request to its answer, retries and
  all, on the boundary (`SideJob::elapsed`), which hands `App` its reading
  before a draw and once more as the answer comes (`App::set_recap_elapsed`).
  The cell takes that last one (`Recap::secs`), so it never says less than the
  row did.
- **They are written as every other duration is** (`format_elapsed`): whole
  seconds rounded down, `1m 4s` past a minute.
- **The row's clock is there from its first frame**, at `(0s)`, so the row
  keeps its shape while it counts. Each second books the one frame that shows
  it (`ui::animation_frame_in`), beside the two its bullet blinks on.
- **The cell leaves out a time of nothing**: a recap over within a second, or
  one from a session file older than the clock, is `● Recap` alone.
- **One nobody asked for is timed too**, though its row never showed: the cell
  reads the same whoever asked.
- **A narrow terminal gives the time up whole**, from the row and the heading
  alike, before it cuts a word of either. The row is built as a slow `/cd`'s
  is (`ui::prompt_cell::under_way_line`), which has the key that stops it where
  this one has its clock.

## What it costs an idle session

Nearly every session holds no recap nearly all the time, so nothing is kept
for one. Its channel, its thread and its client are made for the request and
go with the answer (`tui::recap::RecapJob`, `llm::recap::RecapWriter`), and
the request is cut to its budget on borrowed text before anything is copied.
Twenty recaps of an 8 MB conversation raise the peak by about a quarter of a
megabyte in all and leave nothing that grows (`docs/performance/memory.md` *A
recap is a request and no more*, held by `tests/recap_memory.rs`).

The wait costs one timer in the loop's `select!`, armed only while a recap is
wanted. It draws nothing and polls nothing, and the whole of it is a
handful of wakeups, none of them in phase 179's window
(`docs/performance/idle-cpu.md`). The loop bottom looks whether one is wanted:
one flag read at a terminal that has the focus, and elsewhere a walk back over
the last three turns.

## The offline demo

The dummy is a real backend here too (`docs/testing/dummy-backend.md`):
`DummyAi::spawn_recap` answers 1.2 seconds after it is asked, long enough to
see the row and to press Esc on it. It says that there is no model to tell the
work, quotes the last message, says whether that has its reply or was stopped
before it, and names `/login` and `/model` as the next step, all in the
answer's real form and read back through `parse_recap`. It says nothing of the
replies: signed out of its provider, a conversation a model did work in is the
demo's to tell as well.

## How long, or never

`/settings` → **Auto recap** sets the wait, per directory
(`docs/config/settings.md`): `5m`, `10m`, `30m`, `1h` or `never`
(`AUTO_RECAP_CHOICES`), `5m` until a directory says otherwise. It was half an
hour at first, which most breaks are over before, so the recap was seldom
there for them. What keeps them few is the turns it takes to earn the next one
(`recap::worth_recapping`), not the wait. The row is laid out and saved as
**Ask timeout** is (`docs/tools/ask.md`), and like it takes any other wait from
its variable: `ALTER_ZERO_AUTO_RECAP_SECS=90` for one run, `0` being `never`.
The smoke suite has it at never, and sits out a second of it in phase 206.

At `never` nothing is recapped unasked, and `/recap` still works. Setting it
there while one nobody asked for is being written drops that one.

## Code

| What | Where |
| --- | --- |
| The request and its budget, the answer's parse, when a recap is worth writing, and the wait (pure) | `src/recap.rs`, `prompts/recap.md` |
| The model call: the config, the retries, the answer's cap | `src/llm/recap.rs`, `src/llm/classifier.rs` (`request_with_retries`) |
| The seam: `ReplySource::spawn_recap`, one answer whatever came of it, defaulting to none | `src/stream/source.rs`, `src/llm/backend.rs` |
| The demo's recap | `src/stream/dummy/recap.rs`, `src/stream/dummy/mod.rs` |
| Whether one is wanted, the request being written, its round and epoch, and what lands | `src/app/recap.rs`, with `src/app/turn.rs`, `src/app/compact.rs` and `src/app/keys.rs` letting go of it |
| The command and the setting | `src/app/commands.rs`, `src/settings.rs`, `src/tui/config.rs` |
| The cell and the strip's row | `src/ui/recap_cell.rs`, `src/ui/live.rs`, `src/ui/theme.rs` |
| The record | `src/session.rs` (`RecapRecord`) |
| Focus reports and keys, told to the timer | `src/term.rs`, `src/tui/actions.rs`, `src/tui/ask.rs` (`note_user_activity`), `src/tui/bootstrap.rs` (`shutdown`) |
| Asking, stopping, committing, and the timer | `src/tui/recap.rs`, `src/tui/event_loop.rs`, `src/tui/bootstrap.rs` |
| How long one has been written for | `src/tui/side_job.rs`, `src/tui/view.rs` |
| The file's time | `src/tui/recorder.rs` (`sync_unasked`) |

## Tests

- `recap::tests` — the window, the budget and its fair share, a long message
  keeping its head and tail, the escaping; which of the agent's questions are
  told, and where; which turns are told as stopped or
  failed and why, the goal and the title; the lenient parse and the caps; when
  a conversation is worth a recap; the wait with a terminal that reports its
  focus and with one that never does, its one retry, and that it never fires
  twice.
- `llm::recap::tests`, `llm::backend::tests` — the session's model at its
  default and standard speed, whose request each one is and what it was
  billed, the retries, a runaway answer hung up on.
- `app::tests::recap` — each refusal, what lets go of a recap, whose answer
  lands, how long it says it took, and every condition of the one nobody asked
  for.
- `context::tests`, `session::tests`, `headless::tests` — the model's context
  unchanged by one, the record's round trip, one from before it was timed, and
  `-p` leaving it out.
- `tui::recorder::tests` — the file's time left alone by one nobody asked for.
- `ui::tests::recap_cell`, `ui::tests::animation` — the cell at every width,
  the strip's row, its clock and the frames that one books, its hint, and no
  such row in an agent's session.
- `stream::tests::recap` — the demo's.
- `tests/recap_memory.rs` — the budget above.
- `scripts/smoke.sh 205` — `/recap` in the running app: the row it shows, one
  that lands under Ctrl+O, `--continue`, a quit that a hook holds up, and the
  refusal in an agent's session.
- `scripts/smoke.sh 206` — the one nobody asked for: a terminal that has the
  focus, one that lost it, whose session file is no newer for its recap, and
  one that never says; a user who comes back while it is written and one who
  types; a page left open over the box, and leaving during a `/worktree` that
  outlasts the wait. A stub provider can hold an answer back, so the steps
  that watch the row count or stop a recap, an Esc and a message among them,
  race nothing. It keeps each request to compare and says what each one cost,
  which `/context` has to count. Phase 179 holds the wait to no frames and no
  wakeups, and phase 153 holds `-p` to no focus reports.
