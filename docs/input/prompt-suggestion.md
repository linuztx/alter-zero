# The prompt suggestion

Date: 2026-12-29

Once a turn is over, the message its user is likely to send next is written
into the empty input box, dim. **Tab** takes it, and it is the user's own text
from then on; typing anything else hides it, and emptying the box brings it
back.

```
● Fixed: the cache key left the lockfile out. Shall I add a test for it?

✻ Hatched for 12s · 11:14 PM

────────────────────────────────────────────────── Fix the CI cache ─
❯ yes, add the test                                    ← dim, not typed
─────────────────────────────────────────────────────────────────────
```

It saves typing the obvious: the answer to the question a reply ended on, the
next step of a plan, "run the tests". Where nothing obvious comes next there is
none, and the box is as empty as it ever was.

It is written like the thread title (`docs/screen/thread-title.md`) and the
recap (`docs/slash-commands/recap.md`): one silent request beside the
conversation, on a thread and a channel of its own. It never enters the history
or the session file, and the model never reads it unless the user sends it.

## What the box shows

`App::prompt_suggestion` reads it off the box at every look and keeps no "is it
hidden" of its own, so there is nothing to fall out of step:

| the box | shows |
| --- | --- |
| empty, after a turn that finished | the suggestion, in the `dim` role (`prompt_suggestion_color`) |
| with anything in it, a space included | what was typed, and nothing else |
| emptied again: Backspace, Ctrl+U, Ctrl+C | the suggestion |
| Tab on the suggestion | the suggestion as a draft, in the terminal's own ink, the cursor at its end |
| that draft deleted | the suggestion |
| a `!` command, a Ctrl+R search, the goal editor, an agent's session view | none: the box is for something else there |
| while a turn or a `/compact` runs | none |

- **Only Tab takes it.** Enter on an empty box stays the nothing it was: a stray
  one must not speak for the user. Tab did nothing there before, and the
  suggestion shows only where that was so: with no draft, no band open and no
  running turn to queue behind. The `?` band says `tab to use suggestion` while
  one shows (`docs/input/shortcuts.md`).
- **A taken suggestion is set as a recalled message is** (`App::recall_input`),
  so a path in it opens no `@` picker. It is a draft like any other then: edited,
  sent, or deleted.
- **It is laid out as typed text.** A long one wraps, and the box grows for it
  as it does for a draft, so all of it can be read before Tab takes it and
  nothing moves when it does. The renderers size the box, wrap it and seat the
  caret by `App::composer`, which is the suggestion while one shows and the draft
  otherwise. The caret stays where the first character typed will go, and typing
  that character gives the rows back.

## When one is written

At the first loop bottom after a turn of the main agent's ends, once nothing
runs (`App::prompt_suggestion_request`):

- the turn **finished**. After one the user stopped, or one an error ended, what
  comes next is theirs to say;
- **nothing is left to happen**, by the recap's rule (`App::at_rest`): a subagent
  whose end would start a turn holds it off until then, and a conversation open
  in another terminal has none;
- **the box is empty**. Whoever typed while the agent worked knows what comes
  next, so a draft puts the request off: it is made if they delete that, and
  never once they send it. So does whatever else the box is in use for, a `!`
  or an agent's session;
- the **Prompt suggestions** row in `/settings` is on, as it is by default;
- the run has a screen: `-p` has a loop of its own and asks for none.

One turn is asked about once, whatever comes of it. The answer lands only in the
round and the history epoch it was asked in, so one that comes late says nothing
in a conversation that has moved on.

| what happens | the suggestion |
| --- | --- |
| a turn starts: a message, a goal's next turn, a finished background job | gone, and a request still out is stopped |
| Esc takes that message back before anything streamed (`docs/input/interrupt.md`) | back with the conversation it followed; one that was still being written is asked for again once the box, which has the message in it, is empty |
| a `!` command | gone: it may have been what was suggested |
| `/compact` | stays, and one still being written lands after it: the conversation stands where it did |
| `/clear`, `/resume`, a rewind | gone with the conversation it followed |
| typing | hidden, and a request still out is left to answer: the box may be empty again by then |

A resumed conversation has none until its next turn ends.

## What is asked

One tools-free `[system, user]` request, streamed and drained silently
(`llm::prompt_suggestion`).

- **The prompt** is `prompts/prompt_suggestion.md`, and short, since it goes out
  after every turn. It gives an order to look in: the answer to the question or
  the offer the agent ended on, then all that is left of what was asked for, then
  the obvious next step. Without the second, small models name the first of two
  parts left and drop the other. It asks for the user's own language and style,
  on one line, under twelve words, and for `null` when none of those fits. It
  names the cases, a greeting, an answered question, a check that passed: without
  the last, a clean lint was followed by "run the tests".
- **The conversation** is the recap's excerpt (`recap::Conversation`, *What is
  asked* in `docs/slash-commands/recap.md`) in a smaller frame: the newest six
  exchanges and the goal, in **12 KiB at most** with the prompt
  (`SUGGESTION_PROMPT_MAX_BYTES`), about three thousand tokens. Long messages
  lose their middle, and tool calls, their output and `!` commands are never in
  it, but for the agent's questions. It is read off the history on borrowed
  text, so an old conversation costs what a new one does.
- **What the agent asked** through `AskUserQuestion` (`docs/tools/ask.md`), and
  what the user said to it, stands between their message and the reply, in
  `<questions>`. It is a tool call in the record, and left out as one it had the
  model believe that nothing was asked: "ask me a question", answered in the
  modal, was followed by "you didn't ask me a question". It also lost the
  choices the work goes by. Of three jobs picked there, one done, the two left
  were never suggested. The prompt says that those questions are over: without
  that line a small model answered one that had timed out every time it was
  tried, mostly with a bare "Yes".
- **The config** is the recap's too (`llm::recap::conversation_config`): the
  session's provider and model at the model's own thinking level, off if the
  session has it off, at the standard speed tier, with no search and nothing kept
  on the provider's servers.
- **`ALTER_ZERO_PROMPT_SUGGESTION_MODEL`** names another model of the same
  provider, as `ALTER_ZERO_THREAD_TITLE_MODEL` does for titles: a small, fast one
  does well at a dozen words. A session's "thinking off" is not passed on to it,
  since not every model takes being told.
- **It is the app's own request**, never billed as a message of the user's on
  GitHub Copilot (`docs/providers/copilot.md`). `/context` counts it in **Since
  launch**.
- It is asked again on the session's **Error retry** budget where that can help.
  An answer that runs past 32 KiB or two minutes, thinking included, is hung up
  on. A failure is silent: nobody asked.

## Reading the answer

`{"suggestion": "…"}`, or `null` for none. The last such object in the reply
counts, past a code fence, a preamble or a thought and with any quote left bare
inside it (`prompt_suggestion::parse_suggestion`), as one plain line with no control or
bidi characters, out of the quotes, backticks or bold marks some models put
around the whole of it, as a title is (`thread_title::peel`). A reply without one
is no suggestion, however much it looks like one: a refusal is as short, and must
never be put in the user's mouth. Nor is

- a `/` or `!` command, which the box would take as one;
- anything over 200 characters. A title is cut to its cap, but half a message is
  not one to send.

The user's last message over again is one like any other. Whoever says "yes" to
one offer after another is about to say it again, and a bare "yes" is what models
mostly answer there.

## The offline demo

`DummyAi` suggests the next demo to try, 400 ms after its reply
(`stream::dummy::suggestion`): the first of six prompts the conversation hasn't
asked for, so Tab and Enter walk through a table, a diff, a shell batch, agents,
questions and some markdown, and then it has nothing more to say.

## Where it lives

| part | where |
| --- | --- |
| the request, the prompt, the reading of an answer | `src/prompt_suggestion.rs`, `prompts/prompt_suggestion.md` |
| the model call and its config | `src/llm/prompt_suggestion.rs` |
| when one is due, whose answer lands, what the box shows, Tab | `src/app/prompt_suggestion.rs` |
| the request's thread and its channel | `src/tui/prompt_suggestion.rs`, `src/tui/side_job.rs` |
| the box's rows | `src/ui/live.rs`, `src/ui/layout.rs` |
| the demo's | `src/stream/dummy/suggestion.rs` |

## Tests

The unit tests sit beside each part; `app::tests::prompt_suggestion` has the
rules above, and `ui::tests::prompt_suggestion` the rows, their colour and the
caret. `scripts/smoke.sh 221` drives the whole of it in a terminal: the dim text,
on one row and wrapped, typing over it, Tab, what is sent, `/clear`, and a quit
while one is being written. Every other phase runs with
`ALTER_ZERO_PROMPT_SUGGESTION=0`, since a suggestion in the box is not the empty
prompt they wait for (`docs/testing/smoke.md`).

`tests/live_prompt_suggestion.rs` (`--ignored`, spends real tokens) prints what a
real model makes of short made-up conversations, some with questions the agent
asked, for a person to judge after the prompt changes.
