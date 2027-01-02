# Conversation goals

The command follows the thread goal in OpenAI Codex CLI. A conversation can
have one objective. Setting it asks the main agent to work on it and keep
going across replies. The user owns the objective and can change it even
while a reply streams.

## Composer

Tab on the palette's `/goal` inserts the command and a space. Codex's
repeated-o spelling (`/goooal`) resolves to this same command. In the first
argument on the first line, the palette's band offers `clear`, `edit`,
`pause` and `resume`, filtered by the prefix up to the caret. ↑/↓ and
Ctrl+P/N wrap. Tab fills the word under the caret and leaves the rest of
the draft alone. Esc hides the band. Enter submits the literal draft,
so pressing Enter with the first suggestion highlighted on `/goal ` can
never clear a goal.

Bare `/goal` shows the objective, state, time, tokens and available commands,
or a usage hint. Only an entire trimmed argument matching one of the four
words, ignoring ASCII case, is a control. For instance, `/goal pause the
release` sets an objective. The command runs before mid-turn steering or
queueing. Shell input, agent chats and literal text inside a message keep
their usual meaning.

## Transcript cells

Setting or replacing a goal shows the objective once, in its own cell.
The heading uses the system notice's accent bullet. The objective uses
the tool result's dim corner and hanging indent. For example, submitting
`/goal Check the release notes` and then `/goal pause` leaves these cells.

```text
● Goal set
  ⎿  Check the release notes

● Goal paused
```

Saving an edit shows `Goal updated` over the revised objective. Pause,
resume and clear each leave one line. Cancellations and refused commands
leave no success cell. A prompt hook can withdraw the initial cell along
with the submission. An automatic turn never repeats it.

The initial cell is the original user message with its own presentation.
It keeps the same text, attachments, timestamp and place in the conversation.
The model receives the objective once. Changes during a turn and control
confirmations use local messages. Their text is a snapshot, so a resize,
Ctrl+O or a reopened session shows each objective as it was at the time.
The footer continues to show the current state. An accepted change
dismisses an earlier goal refusal, such as the notice that no goal is set.

In Ctrl+O, the heading stays visible when scrolling inside a long
objective. The dim `Goal instructions` entry shows what the model received
after a change, the `goal_update` block word for word; the opening
`user_goal` is in Ctrl+D. Only an edit has the bold `Goal updated` heading.

## Changes

An unfinished goal needs confirmation before replacement. Editing opens a
prefilled multiline textarea. Enter saves a nonempty objective and Esc or
Ctrl+C cancels. Edits keep the counters and paused or stalled state. A
completed goal can be edited or explicitly resumed. Replacement resets the
counters. Editing or resuming cannot replenish a spent token budget.
Pausing or clearing prevents further goal turns. An in-flight
reply can finish, and interrupting it pauses an active goal. Clearing a
goal leaves the conversation intact.

## Execution

A new goal submitted from idle takes the ordinary prompt path, including
paste expansion, attachments, secret masking and `UserPromptSubmit`.
Steering carries no pictures, so a goal with attachments waits for an
idle composer, and so does confirming its replacement if a turn started
while the page was open.
The transcript path exists when the hook runs. The real backend shares its
opening-hook verdict with the title worker and the recorder. Until approval
the recorder holds the submission off disk. A refusal or an interruption
before approval restores the previous goal and the `/goal` draft. Once
approved, even a first turn interrupted before output keeps its objective
and pauses the goal. See `docs/extensions/hooks.md`.

The command creates the active goal before the first model request.
The request derives one block from the original `UserGoal` message, at
its position in user context. For `/goal Check the release notes`:

```text
<alter_zero_internal_context source="user_goal">
  User set the goal: "Check the release notes"
  User set goal status: "active".
</alter_zero_internal_context>
```

The objective is JSON-quoted in full, including any annotated image paths.
The status describes the submission, not the live goal on a later replay.
There is no extra opening note or request to look up the status. The hook,
transcript and editor still use the original text. Older sessions with a
separate opening `Goal` note replay the original message and note together.

All later model instructions use `source="goal_update"` to distinguish them
from a new submission. This includes edits, resumes, continuations, stops,
budget warnings and restored state. For example, `/goal pause` sends:

```text
<alter_zero_internal_context source="goal_update">
  The conversation goal is paused.
  Stop goal work until the user explicitly resumes it. Continue responding to unrelated requests.
</alter_zero_internal_context>
```

Both kinds of block escape a literal closing tag inside the quoted objective.

`App` arms the next goal turn only after an explicit activation or work on
an active goal. The normal turn dispatcher drains queued input and pending
background results first. An open goal editor or confirmation defers a
continuation until the choice is settled. The next goal turn refreshes
project instructions, the branch and listings. Its prompt travels in
history as a cell-less `HookNote` at the frontier of the model request.
This leaves the system prompt stable and adds no user bubble, input-history
entry, submission hook or permission classifier request. The reviewer in auto
mode is told the objective once, as the user set or edited it, among the other
things they said (`docs/tools/permissions.md` *The user's words decide*); an
objective the model gave itself is not.

An objective is task data. It grants no additional authority. Continuations
and active changes name the active goal and include the entire JSON-quoted
objective when it fits in 700 bytes. Only when it does not fit do they ask
for `get_goal` before acting: a partial preview could omit a restriction.
The full objective remains editable. The interactive main agent can call
`create_goal` when explicitly asked and `update_goal` to finish, report a
blocker or pause on request. See `docs/tools/tools.md`.

Mid-turn changes use a separate slot on the running turn's steering queue.
Only the latest change needs delivery. The agent acknowledges that change
by recording its note just before the next model round. A revision number
distinguishes two edits even when both objectives exceed the preview
limit. While a change awaits delivery an older tool call cannot overwrite
it. If a turn ends before delivery, a stop or clear is recorded after the
turn's results. A quit or `/clear` can interrupt delivery after the goal
snapshot was saved. When reopening the conversation, the app checks its
last goal instruction and restores a missing stop before the first request.

Both manual and background compaction place the current goal state after
the summary. A separate `Goal state` note keeps a stale summary from
reviving old work. It stays out of the next summarizer request and leaves
the running agent responsible for acknowledging any pending edit. See
`docs/context/background-compaction.md`.

## Progress and stopping

The footer and bare `/goal` use the same counters. Work time comes from the
injected turn clock. The lead and child agents contribute uncached input
and output tokens reported during goal work. Pauses, local shell commands
and compaction do not charge the goal. At the optional budget the agent
gets a warning to wrap up. The remaining usage of that turn still counts.
A verified completion can be reported even by the request that used
the last tokens. It withdraws the outstanding budget warning. An edit
that the model has yet to read still takes precedence over a completion,
even after the budget note that displaced it has been read.
Further automatic turns stop.

A provider error stalls work or records a usage limit. Three consecutive
failed attempts without successful tool work, three empty replies or
repeating the same answer three times without progress also stall work.
Failed task calls and groups of unsuccessful foreground agents count
as failures. A successful agent in a group or a background launch
counts as progress.
The model can report a persistent blocker through `update_goal`. An edit
or resume gives the agent another chance. Tools must be enabled in
`/settings` to start or resume a goal. The offline demo handles explicit
requests one at a time.

## Lifetime

The current goal travels beside the conversation's title in its JSONL
rollout. The latest valid snapshot wins, with an explicit record for a
clear. Old files have no goal. A rewrite keeps the current snapshot and
a fork gets an independent copy. Loading a conversation never starts
unattended work. Reopening a writable session, a fork of a read-only one
included, pauses unfinished active work before any new prompt. A rewind
that cuts the note which stopped or edited a goal restates the current
state, so the model never reads a paused or cleared goal as active, nor
an edited one as its old objective. Rewinding to a goal cell
recalls it as `/goal {objective}`. An interactive resume without a
startup prompt offers to continue paused, stalled and usage-limited
goals. Its first answer leaves things as they are: `Leave paused`, or
`Leave stopped` for a stalled or usage-limited goal, whose reason stands
beside the objective. Declining preserves that reason. A new conversation
starts without a goal. Read-only, headless and child sessions
cannot start automatic goal turns. See `docs/sessions/resume.md`.

## Coverage

`src/app/tests/goal.rs` covers the controller. `src/ui/tests/goal_view.rs`
covers the editor, confirmations and footer. Smoke phases 193–196
drive the real composer, restarts, prompt approval, the tool loop,
queued input, budget exhaustion and forking a read-only session against
the demo and a local provider.
