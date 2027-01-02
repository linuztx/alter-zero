# A turn never ends on a reply that isn't one

The agent loop (`llm::agent::run_agent`, `docs/tools/tools.md`) used to decide a
turn was over by one rule: **a round that asked for no tools is the model's
answer.** That rule ended turns on rounds that answered nothing:

```
● I'll look at the current model first, so I know what's wrong with it.

Called Brave-devtools 2 times (ctrl+o to expand)

Thought for 3m 42s · 4.1k tokens (ctrl+o to expand)

Conjured for 4m 33s · 95.3k tokens (60k cached · 3k written)

❯ continue
```

Two tool rounds, then a round that only thought — and the turn closed on its
summary, with nothing said, until the user typed `continue`. Now a round
that ends **unfinished** is answered the way a user would answer it, inside
the same turn, and a turn that still gets nothing says so in red rather than
looking finished.

## What ends a round without finishing it

Five things, each a stop the providers document:

- **An empty reply.** The model ends its turn with no text and no tool call.
  Anthropic documents it for Claude — "exactly 2–3 tokens with no content",
  `stop_reason: "end_turn"`, "particularly after tool results" — and other
  models have been reported doing the same after a tool round. Nothing about
  the stream is wrong; the model simply stopped.
- **The output cap, spent thinking.** Reasoning and reply share one output
  budget, so a long thought can spend all of it before a word of the reply
  is written. The provider says so — `finish_reason: "length"` on Chat
  Completions and Ollama, `stop_reason: "max_tokens"` on Anthropic, a
  `response.incomplete` whose `incomplete_details.reason` is
  `max_output_tokens` on the Responses API — but the loop never read it.
  The thought on screen can look small while this happens: Anthropic's
  `display: "summarized"` (`docs/providers/claude.md`) streams a summary of the
  thinking, not the thinking, and a chat provider that applies its own low
  default output cap (the app sends no `max_tokens` there,
  `docs/llm/prompt-caching.md`) hits it after a modest one.
- **The output cap, mid-reply.** The same stop with part of the reply shown:
  the turn ended on half a sentence, looking like an answer.
- **The context window.** Anthropic's `model_context_window_exceeded`: the
  reply filled the model's whole context before it finished.
- **A content filter.** `finish_reason: "content_filter"` (and the Responses
  API's `content_filter` reason), or `sensitive` on Z.ai's API: the provider
  omitted the rest of the reply.

## Classified where the wire speaks, decided where the loop runs

**The wire's half** is one question with one answer per spelling.
`StreamOutcome::stop_reason` (`src/llm/openai.rs`) folds every wire's
finish reason into the crate's own `StopReason` — `Finished`, `OutputCap`,
`ContextWindow`, `ContentFilter`, `Refused` — case-insensitively, so a shim
passing a provider's `MAX_TOKENS` through reads the same. The Responses drain
now carries `incomplete_details.reason` as the finish reason (it used to keep
only the bare status, `incomplete`, which said a response was unfinished but
not why). No reason at all — a shim that never sends one — is a finish.

`llm::backend::round_outcome` then maps a finished stream to what the loop
acts on, purely, so every branch is a unit test:

| the stream | the round |
| --- | --- |
| asked for tools | `ToolCalls` — whatever the stop reason, a finished call runs; `cut_off` when the cap stopped it (*A call cut off part-way*) |
| filled the context window | `Failed`: the conversation has no room for a continuation either, and the message points at `/compact` |
| was stopped by a content filter | `Failed`, naming the filter: asking again meets the same filter |
| hit the output cap | `CutOff { text, call }`, the reply so far kept, and the call it was writing when its wire dropped it |
| anything else, one the model broke off declining included | `Complete { text }` — empty or not |

Whether an **empty** `Complete` may end the turn is deliberately not the
wire's question: it is the same fact on every provider, and the loop is
where the turn's other ending rules already live.

**The loop's half** (`run_agent`) treats two rounds as unfinished — a
`Complete` whose text is empty or whitespace, and any `CutOff` — and answers
each with a **continuation prompt in a new user message**:

- `Empty reply`: *[system] Your last response was empty: it had no reply
  and no tool call. Continue with the task — no apology, no recap. If the
  task is already done, reply with a short summary of what you did.*
- `Reply cut off`: *[system] Your last response was cut off at the output
  token limit. Continue directly from where it stopped — no apology, no
  recap. Keep your reasoning short, and break the remaining work into
  smaller steps.*

The `[system]` tag is the one the derived context gives every notice the
app speaks (`docs/context/context.md`): the prompt rides a user message, and
untagged the model would read the app's words as the user's.

What was said before a cut is kept as an assistant message, so the
continuation reads where it left off. An **empty** reply is never sent back:
Anthropic's stop-reason guidance is explicit — "Sending the empty response
back won't help", and the fix is to "add a continuation prompt in a new user
message rather than retrying with the empty response" — and an empty
assistant message is refused on that wire anyway. The empty-reply prompt
leaves the model a way to finish properly (*reply with a short summary*),
since a model that ended because it was done needs to say so, not to invent
more work.

The prompt is recorded with the event the `Stop` hook's continuation already
uses, `StreamEvent::HookNote` (`docs/extensions/hooks.md`), under the label above. That
one choice is the whole integration, because everything that event does is
what a continuation needs:

- the loop flushes the streamed text before it, so the continuation streams
  as its own message (invariant 4);
- it records the cell-less `HistoryItem::HookNote`, so the **Ctrl+O
  transcript shows why the turn kept going** — `● Empty reply` over the
  prompt — while the inline view stays as clean as it is after a hook's
  continuation;
- `context::context_messages` replays it as the user message the model
  read, so the next turn's context — and the retained wire prefix
  (`docs/llm/prompt-caching.md`) — agree with the request that was sent;
- the rollout round-trips it, so a `/resume` restores it;
- a subagent's fold and its `RunRecorder` already handle it
  (`docs/agents/agent-progress.md`), and a `/compact` turn's notes never enter the
  conversation's record, so a summary that came back empty just arrives a
  round later. One cut off at the output cap is finished by the next round,
  and a retry of that round keeps what the first one wrote
  (`docs/llm/offline.md` *A connection lost mid-reply*).

## Bounded, and loud when it runs out

`MAX_CONTINUATIONS` (2) counts **consecutive** unfinished rounds — three
attempts in all, the bound Anthropic's own continuation example uses
(`max_attempts=3`). A round that makes progress — a tool call, or a real
answer a `Stop` hook sends back for more — earns the budget back, so a long
task that stalls now and then is never cut off for it, while a model that
will not reply at all costs three requests, not an endless loop. Esc stops
it at any point, as it stops everything; a turn cancelled just as an
unfinished round comes back asks for nothing more.

The third unfinished round in a row ends the turn **the way a failure
does** — a red notice through `StreamEvent::Error`, with `StopFailure`
fired first (`docs/extensions/hooks.md`): `unknown` for replies that never came,
`max_output_tokens` (Claude Code's error type for it) for replies that kept
being cut off. Each notice carries its own way out, since the user meets it
as a bare red row:

- *The model stopped without replying, even after being asked to continue 2
  times. Send a message to try again, or switch models with /model.*
- *The model's reply kept getting cut off at its output token limit, even
  after 2 continuations. Ask for the work in smaller steps, or lower the
  thinking effort with Ctrl+T.*

The model reads it too, next turn, as the `[error] …` entry every red
notice derives into (`docs/context/context.md`).

`Stop` and `SubagentStop` fire only on a real answer — never on the empty
round, and never on a turn that ran out — so a hook sees the reply it was
written to check.

**One empty reply is an ending**: the one behind a message the turn has just
sent the user with persistent mode's `send_message_to_user_async`, with no other
call to answer for and no task left open on its list (with one, it is asked to go
on once). Everything was said, and
being asked to continue would have it said twice. The turn ends there, and `Stop`
is given the message as the reply
(`docs/llm/persistent-mode.md` *Telling the user*).

## A call cut off part-way

The output cap can stop a reply in the middle of a **tool call**, and a
`write` is the call most often still being written then: a whole file is the
longest thing a model generates in a turn. The wires disagree about what is
left of the call, so the app made the model read two different wrong things:

- **Chat Completions and Anthropic keep it**, its arguments half a JSON
  object. It ran and failed on `invalid tool arguments: EOF while parsing a
  string at line 1 column 4821`, which says neither that the reply was cut
  off nor that nothing was written, and the model often wrote the same file
  again, to be cut off again — the loop had no bound on that, since a round
  with a call counted as progress.
- **The Responses API drops it** (ChatGPT, Meta, xAI). A call arrives whole,
  on its `output_item.done`, and a cut call never gets one. The round then
  looked like a reply cut off mid-sentence, and the continuation said
  *continue directly from where it stopped* — which a model halfway through
  a file read as "paste the rest", so the rest of the code arrived in the
  reply and no file was written.

Now a call the cap cut off **never runs**, and the model is told what
happened, the same way on every wire:

- **A kept call** is answered by the loop instead of the executor. A round
  the cap stopped comes back `ToolCalls { cut_off: true }`, and a call whose
  arguments are not a whole JSON object (`arguments_whole`, read with
  `serde::de::IgnoredAny`, since a `write`'s can be a whole file) resolves
  the way a refusal does — its `ToolStart`, then a `ToolRejected` — without
  a hook, a permission prompt or the executor, since nothing would run. Its
  red cell says `Cut off at the output token limit · never ran`, under a
  header that names the file when its path closed before the cut
  (`tools::summarize_call` reads half an object as the streaming preview
  does), and the model reads: *This `write` call was cut off at the output
  token limit before its arguments were complete, so it never ran and
  nothing was changed. Make it again with less in it: write a long file in
  parts — `write` its first part, then add the rest with `edit` calls.* The
  rollout records the call with the error kind `cut_off`
  (`docs/sessions/rollout-records.md`). A whole call in the same round still runs.
- **A dropped call** is named by the wire: `StreamOutcome::unfinished_call`,
  the tool of a call that opened or streamed but was never delivered
  (`responses::ToolStreams::unfinished`, and Anthropic's
  `MessageAccumulator::unfinished_call` for a `tool_use` block the stream
  never closed). The round comes back `CutOff { call: Some("write") }`, and
  the continuation — labelled `Tool call cut off` in Ctrl+O — says the call
  never ran, with the same advice, instead of asking for the rest of the
  reply.
- **A round of nothing but cut calls** made no progress, so it counts as
  unfinished: it spends a continuation (without a second prompt — the
  results already said why), and the third in a row ends the turn on the
  `max_output_tokens` error above, rather than looping for as long as the
  model keeps trying.

On screen, a dropped call's streaming cell goes when its round ends
(`docs/tools/write-streaming.md`); a kept one becomes the red cell.

## A model that declines

Declining is an answer, and asking again gets the same one. A request the
model declines at once has failed, for the reason the model gives. A reply it
breaks off to decline ends there, `Refused`, and what it had said by then
stands. A content filter that stopped the reply as well stays the reason, since
that one fails the turn and says so.

- **Anthropic** ends the stream for it, `stop_reason: "refusal"`, and may send
  an explanation (`docs/providers/claude.md`).
- **OpenAI** sends the model's words apart from the reply: a `refusal` beside
  `content` on Chat Completions, which OpenRouter has too, and
  `response.refusal.delta` and `response.refusal.done` on the Responses API.
  The stream then ends as any other does, `stop` or `completed`. Left unread, a
  declined request was an empty reply: the loop asked for one twice more, then
  said that the model had stopped without replying.
- **A gateway** in front of a Claude model may send no words at all, and only
  end the stream for it: `finish_reason: "refusal"`.

The model's words are never reply text (`StreamOutcome::or_declined`). A
`/compact` that took them for one would leave the conversation an apology for a
summary, and a title and a verdict are read out of a reply too. So nothing sees
them until the stream is over, and a refusal that has no end is hung up on after
4 KiB (`REFUSAL_MAX_BYTES`), far more than the error shows of it.

## What it looks like

Inline, the empty round's `Thought for …` cell stays where it settled, and
the next round streams under it — its own thought, its answer, then the
turn's summary. Nothing is added to scrollback for the continuation itself:
like a hook's, it is the transcript's to show (Ctrl+O), and the context's to
carry (Ctrl+D).

## Why not something else

- **Re-send the same request.** The empty reply is what that request
  produced; Anthropic's guidance names doing this as a mistake, and a cap
  spent thinking is spent again.
- **Raise the output cap.** The app keeps no per-model output cap — a
  model's entry holds its context window, a different number
  (`docs/providers/claude.md`) — OpenAI's reasoning models refuse `max_tokens` for
  `max_completion_tokens`, and OpenRouter reserves the whole cap against the
  account's credits before it runs a request (`docs/llm/prompt-caching.md`). A
  continuation works on every wire as it is.
- **Show an error at once.** The user's next move is almost always
  `continue` — so the loop makes it, and keeps the error for when it does
  not help.

## Known limitations

- **A continuation is a new message.** A reply cut mid-sentence and
  continued reads as two bullets, the second picking up where the first
  stopped. A subagent's answer is likewise its last message, the rule a
  `SubagentStop` continuation already follows: the part before the cut is on
  its record as a progress update (`docs/agents/agent-progress.md`).
- **A Responses round cut off after some of its calls were delivered**
  runs those, and drops the one still being written without a word to the
  model: the round has calls, so it is no cut-off reply to continue, and the
  dropped call never reached the loop to be answered.
- **Prevention is not here.** Anthropic's first cause for an empty reply is
  a user text block straight after the tool results, which teaches the model
  that its turn ends there. An image a tool returns (a `read` of a picture,
  an MCP screenshot) rides exactly that shape today: the `[image] …` note
  and its picture follow the results as a user message, which the
  Anthropic wire merges into the `tool_result` message (`docs/tools/tools.md`
  *Image reads*). Moving the picture into the result itself, where
  Anthropic accepts it, would remove that pattern on that wire; it is a
  separate change across the message model, four wires and the context
  replay.

## Tests

- `llm::agent::tests` — the loop: an empty reply, a whitespace one, one behind a
  message the turn had just sent and one behind a message it had gone on working
  from, a cut-off one with and without text, `Stop` hearing only the answer, the
  give-up on
  each kind with its `StopFailure` type, progress earning the budget back, an
  Esc under an unfinished round, the prompts' `[system]` tag, and the errors'
  wording; a cut call answered and never run, a whole one beside it run,
  rounds of nothing but cut calls giving up, and a dropped call's
  continuation.
- `smoke.sh` Phase 138d — both wires against one stub, in tmux: a `write`
  the Responses API dropped must leave no cell behind for the next write to
  fold into, the continuation must name it, and one Chat Completions kept
  must resolve red as cut off with no file written.
- `llm::backend::tests` — `round_outcome` for every stop reason, and
  `stream_round` against a loopback stub that stops at its output cap.
- `llm::openai::tests` / `llm::responses::tests` — every wire's spelling of
  a stop, the Responses API's `incomplete_details.reason`, and both of OpenAI's
  wires declining at once, midway and without end.
- `tests/wire_history.rs` — end to end through a real backend: the request
  after an empty reply carries the prompt and nothing for the reply, the
  request after a cut-off one carries what was said and then the prompt, and
  the next human turn sends both as the provider saw them — the cut-off case
  on a rebuilt backend, from the records alone.
- `tests/live_unfinished.rs` — the Anthropic Messages wire through a Console
  sign-in, `#[ignore]`d (the rotating refresh token writes back to
  `ALTER_ZERO_LIVE_TOKEN_STORE`): a 40-token cap stops a count from 1 to 30
  part way with `stop_reason: "max_tokens"`, and the continuation finishes
  it in the same turn (when written, the first round stopped at 20 and the
  second went on from 21 to `DONE`); the request an empty reply is
  continued with — the question and the prompt side by side — is answered.
- `scripts/smoke/phases/146-emptyreply.sh` — the real binary against stub
  providers that reply with nothing, stop at the cap while thinking, and
  never reply: the recovered answers, the `Thought for` cell, the prompt in
  Ctrl+O and in Ctrl+D, the request counts, and the red notice that names
  `/model`.
