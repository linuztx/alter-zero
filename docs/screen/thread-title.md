# The thread title

The main conversation's **name**: a few words the model writes after every
message you send, set into the input box's top rule as a lit chip — the
place the agent session view names its agent (`docs/agents/agent-tool.md`).

```
────────────────────────────────────────────── Current world chess champion ─
❯
─────────────────────────────────────────────────────────────────────────────
```

It answers one question at a glance — *what is this conversation about* —
for a terminal that holds a conversation all day, or one of several open
side by side, and it is the name `/resume` lists the conversation under
later (*In `/resume`*, below). Like the rest of the screen's furniture it
never enters the conversation's history, and the model never reads it back.

## When it is asked for

Every user message the **main** agent receives asks again:

- a message sent from the composer, a queued one sent at a turn's end, and
  the `[PROMPT]` given on the command line — all of them start their turn
  through `Session::start_turn`;
- a message typed while a turn runs, once the turn takes it
  (`StreamEvent::Steered`, `docs/input/queue.md`).

Nothing else does: not the automatic follow-up turn about a finished
background job (its prompt is the loop's, not the user's), not `/compact`,
not a message typed into an agent's session view (that is the agent's
conversation), not a headless `-p` run (no screen to show it on), and not
while the **Thread title** setting is off.

The request runs **beside the turn**, on a thread of its own, and answers on
a channel of its own (`Wake::Title`): the agent does nothing for it — no tool
call, no extra round — and the first message of a conversation usually has
its title before the reply's first word. It is deliberately not a
`StreamEvent`: an event from another thread landing mid-attempt would clear
the turn's retry floor (`App::track_attempt`), and a late one would arrive
after the turn it belonged to had ended.

It does wait for one thing: the turn's **opening hooks**. `SessionStart` and
`UserPromptSubmit` run on the turn's thread before its first request
(`docs/extensions/hooks.md`), and a `UserPromptSubmit` hook may refuse the
prompt — a secrets filter, say — so that it never leaves the machine. The
title request must not send it anywhere either. `LlmBackend::spawn` hands
each turn a `PromptClearance`, and the title thread sleeps on it (a bell,
never a poll) until the turn clears its prompt; a refused prompt, a turn
stopped before its first request and a turn whose thread ends any other way
all refuse it, and the request goes nowhere. With no hooks to run, the turn
clears its prompt as it starts and the wait is over almost at once. A
message the turn takes mid-turn asks after its turn has cleared:
`UserPromptSubmit` only rules on a turn's own prompt.

## What is asked

The request is shaped like auto mode's classifier's
(`docs/tools/permissions.md`), the app's other silent side call:

- **one tools-free `[system, user]` request**, streamed and drained silently
  (`OpenAiClient::stream_chat`) — the five wire formats behind one call;
- **on the session's provider and model**, from
  `classifier::verdict_config`: no thinking mode, so the model reasons at its
  own default, and the standard speed tier, since priority processing bills
  plan usage for a few tokens. `ALTER_ZERO_THREAD_TITLE_MODEL` names another
  model on the same provider — a cheap, fast one is all a title needs — the
  way `ALTER_ZERO_CLASSIFIER_MODEL` does for verdicts;
- **never billed as the user's**: on GitHub Copilot a round the user's text
  closes is a premium request, and this one closes on a user message of the
  app's making, beside a message that already paid. The title's client is a
  side request (`OpenAiClient::as_side_request`), whose every request goes
  out as the agent's (`X-Initiator: agent`, `docs/providers/copilot.md`);
- **retried** on the session's **Error retry** budget, for a failure asking
  again can fix, inside the classifier's 30-second window — and never for a
  host that cannot be reached: a title is not worth waiting for the network;
- the **system prompt** is `prompts/thread_title.md` (`THREAD_TITLE_SYSTEM_PROMPT`);
- the **user message** is the conversation's current title, when it has one,
  and its newest eight user messages, oldest first, each cut to 500
  characters — `&`, `<` and `>` escaped, so a message cannot close its own
  tag and write the prompt's structure:

  ```
  <current_title>Current world chess champion</current_title>

  <user_messages>
  <message>who is the current world chess champ</message>
  <message>and who was before him?</message>
  </user_messages>

  Answer with the JSON object alone.
  ```

The user's own words name a conversation; the replies, the tool output and
the `<system-reminder>` are left out, which keeps every request small. The
current title is the memory past the window: a conversation of forty
messages is named from its newest eight *and* the name it already has.

The answer is `{"title": "…"}`, its form read leniently (`parse_title`): a
code fence, a preamble or a printed thought before the object is skipped, and
a line break written raw inside the title is a space, and a double quote left
bare inside it is a part of it. Its content is not: a
reply with no such object is no title, even a bare line that looks like one,
since a refusal is just as short — *I cannot help with that.* must never
become the conversation's name. The title is then cleaned to one line —
whitespace collapsed, bidi overrides dropped, wrapping quotes, backticks or
bold peeled off (not those of a title that opens and ends on words it quotes,
`` `a` or `b` ``), a heading's `#` (not a ticket's `#123`) and trailing `.`,
`!` or `?` stripped, or their full-width forms (`。`, `？`, `！`) in a title
written in Chinese or Japanese — and capped at 80 characters. Nothing left is
no title. There is no repair turn, unlike a verdict's: the next message asks
again anyway.

## Keeping it stable

Codex names a thread **once**, from its first message, and never again
(`codex-rs/tui/src/app/thread_title.rs`): stable, but a conversation that
moves from one task to another keeps the first one's name. Here every
message asks again, and stability is asked for instead:

- the request carries the **current title**, and the prompt says to answer
  with it exactly while the latest message continues the same task or
  subject — a follow-up, a correction, a thank-you, a "yes" — and to choose
  a new one only when the conversation has moved on;
- an answer that differs from the current title **only in case or spacing**
  keeps the current one (`same_title`), so a model that re-capitalizes
  cannot make the chip flicker.

## When it goes

- **Rounds.** Each request carries a round, and only the newest request's
  answer applies. A newer request cancels the older one's thread, which is
  parked in `reaping` and never joined on the loop.
- **Epochs.** A title belongs to the conversation it named: `/clear`, a
  resume and a rewind (Esc Esc) each start a new history epoch
  (`App::history_epoch`), and the title of the old one disappears with it.
  After `/clear` or a rewind the next message names the conversation from
  scratch, while a resumed one comes back under its own (*Saved with the
  conversation*, below); an answer that was in flight across the change is
  dropped.
- **Failures.** A request that failed, or an answer with no title in it,
  changes nothing: the title keeps, and a conversation that has none shows
  none.
- **A message taken back.** Esc before the turn has shown anything pulls
  the message back into the composer (`docs/input/interrupt.md`), and a
  `UserPromptSubmit` refusal does the same. Either way the title goes back to
  what it was before that message — none, for a conversation's first — and
  the request asked for it is dropped, its answer with it
  (`App::withdraw_thread_title`). A message can also be taken back before it
  has asked, as an MCP prompt's command is when its text never loads
  (`docs/extensions/mcp-prompts.md`); a request still out for the message
  before it then goes on (`App::thread_title_request_stands`).
- `/fork` keeps it — the copy is the same conversation.

## Saved with the conversation

The title rides the conversation's rollout as a sidecar record
(`docs/sessions/resume.md`), `{"type":"thread_title","payload":{"title":…}}`
(`session::thread_title_line`) — not a history item, so the transcript and
the context the model reads never see it, and a build from before it skips
the unknown record type. The newest record is the conversation's name
(`Rollout::title`), and a file with none resumes untitled until its next
message.

- **When it is written.** The recorder (`SessionRecorder::set_title`) is
  handed `App::recorded_thread_title` before every sync — the loop bottom's,
  the turn start's and the quit's (`Session::sync_rollout`) — and keeps the
  newest one on disk as a watermark, the model record's pattern
  (`docs/sessions/session-model.md`): a title that differs is written at the
  next sync, after the message that asked for it, an unchanged one is not
  written again while it is within reach (below), and a title alone never
  creates a file. Whatever write carries it — an append, a new file's first
  write, a rewrite — the title is that write's **last line**, after the
  items, the usage and the checkpoints it writes.
- **Kept within reach.** The newest title line always starts within
  `session::TITLE_REACH` (32 KiB) of the file's end: once more than that
  would lie between its start and the end, the write that passes the mark
  ends with the same title again. The recorder counts the distance as each
  write lands (`SessionRecorder::title_reach`) and takes it over from the
  file it adopts (`Rollout::title_reach`, measured by the resume's own
  read). That is what lets `/resume` find the name by reading only a file's
  tail (*In `/resume`*, below): otherwise the newest title could lie
  anywhere, after the message that renamed the conversation and before
  megabytes of the turns since. A short conversation writes one record per
  change; a long one, one more line every 32 KiB at most.
- **Taken back.** A message an undo or a refusal takes back bumps the
  history generation, so the recorder rewrites the file without it, and the
  rewrite writes the title the conversation has *now*, last: the one before
  that message, or none. A rewind and `/clear` start a conversation with no
  title, and their rewrite or new file records none. So the file never names
  a conversation after a message that is not in it, and no record is needed
  to say a title went.
- **Brought back.** `--continue`, `--resume`, a `/resume` pick, the
  open-elsewhere notice's read-only view and its `f` fork all name the
  conversation they load from its file (`App::restore_thread_title`), on the
  first frame already. The title is cleaned on the way in as an answer is
  (`thread_title::clean_title`), so a file edited by hand cannot put a
  control sequence on the rule. It is the **current title** the next request
  carries, so a follow-up keeps it as it would have before the quit.
- **The row off.** The recorded title is the conversation's whatever the
  **Thread title** row says, so a session that hides it still resumes under
  the name it had.
- **`/fork`.** The copy's file is written under the same name, after the
  history it copies (`SessionRecorder::fork`); the original keeps its own.
- **`/worktree` and `/cd`.** Continue, and any `/cd` once something was said,
  carry the conversation on in a session built anew in the other directory
  (`docs/sessions/worktree.md`), so the title crosses with it
  (`CarriedConversation`) and the copy's file records it with the history it
  writes as it lands (`Session::carry_conversation`). `/worktree`'s Resume
  loads a file, which names the conversation as `--resume` does.

## Where it shows

On the composer's top rule, right-aligned, dressed exactly as the agent
session view's label (`docs/agents/agent-tool.md`): a lit chip in the
theme's accent under its on-accent ink, the rule resuming for one glyph
after it, clipped to **half the rule** with `…` so a long title keeps its
head and the rest still reads as a rule — a cut that lands on a space drops
it, so the mark follows the word (`World chess…`) — and dropped on a rule
too narrow to hold the mark and one real character (`composer_rule_label`).

Inside an agent session view the label names that agent instead; going back
to the main conversation brings the title back. A composer-replacing page —
a picker, a menu, a permission prompt — has no rule to carry it.

The [terminal title](terminal-title.md) follows the main conversation
even when the rule is hidden or names a subagent. It uses the full name
before clipping. Turning **Thread title** off removes that part from
the terminal and [Herdr Desktop](../cli/herdr.md#herdr-desktop), leaving
the project in the default mode.

## In `/resume`

The picker lists each saved conversation under its title, so the name a
conversation had on the rule is the one it is found by later
(`docs/sessions/resume.md`): its row, the transcript preview's session line
and the search line's `Archived “…”` all say `SessionSummary::name` — the
title, or the first message, as before, for a conversation that has none.
The search matches both, the title and what was asked.

```
  Resume a previous session

  › 5m ago      Plan hiking trip to alps     ← its title
    2h ago      ! cargo test                 ← no title: its first message
```

- **Read from the tail.** The listing reads each listed file's head for its
  meta line and first message (`session::scan_head`), as it always has, and
  then, through the same open file, its last `TITLE_REACH` bytes for its
  newest title (`session::newest_title` through `tui::resume::title_in_tail`),
  where the recorder keeps it — starting a byte earlier, so a title line
  that starts right at the reach is kept. No file is read whole to list it:
  at most 32 KiB more of each of the 200 files a picker lists, into one
  buffer the listing reuses, read newest line first; only a line naming
  `"thread_title"` is parsed, so the tool output around it is searched,
  never tokenized.
- **Cleaned** as a resumed title is (`thread_title::clean_title`), so a file
  edited by hand cannot put a control sequence in the list. A newest record
  that cleans to nothing names nothing, as it would on the rule.
- **The row off.** With **Thread title** off the picker reads no titles and
  lists first messages: no title is shown anywhere while it is off.
- **Why the tail.** The newest title could be found by reading the whole
  file — but the listing reads up to 200 files at every open, and usually
  keeps to the first three lines of each (`docs/sessions/resume.md`). Codex keeps thread
  names in an index of their own (`session_index.jsonl`): a second copy of
  each name, which every path that writes one — a fork, a carried
  conversation, a rewrite taking one back — would have to keep in step, a
  copied rollout would leave behind, and every rename would grow. Here the
  rollout stays the only record of its name, kept where a bounded read
  finds it.
- A file whose newest title lies further back than the reach — one a
  development build wrote before the reach was kept — lists under its first
  message until it is written again.
- `/worktree`'s **Browse worktrees** names a checkout's newest conversation
  the same way (`docs/sessions/worktree.md`).

## The offline demo

The dummy is a real backend here too (`docs/testing/dummy-backend.md`):
`DummyAi::spawn_thread_title` answers 400 ms after the request, inside its
own reply's startup pause, so the demo shows the title before the reply
starts. It writes the answer in the contract's own `{"title": …}` form and
reads it back through `parse_title`. The title is made from the latest
message's words (`stream::dummy::title`): the filler words dropped (`who is
the`, `can you`, `please`), the first five that are left, the first letter
capitalized — *who is the current world chess champ* is titled `Current
world chess champ`. With a title already set, a message that shares a word
with it, or has fewer than two words of its own (`thanks`, `go on`), keeps
it — the stability the prompt asks a model for — and a message about
something else renames the conversation. The prompt the demo's
`UserPromptSubmit` refuses (`hook demo: block my prompt`) is never titled,
as a real backend never sends a refused prompt for one.

## Turning it off

`/settings` → **Thread title** (per directory, `docs/config/settings.md`),
seeded for a run, and never saved, from `ALTER_ZERO_THREAD_TITLE`. Off, no
request is sent and no title is shown, on the rule or in `/resume`; on
again, the conversation's title is back if it is still the same
conversation. The smoke suite pins it off
(`scripts/smoke/lib.sh`), since a title on the rule would change every
phase's composer row; phase 184 turns it on.

## Code

| What | Where |
| --- | --- |
| The request, the prompt, the answer's parse and the stability rule (pure) | `src/thread_title.rs`, `prompts/thread_title.md` |
| The model call: the config; the prompt's clearance | `src/llm/thread_title.rs` |
| …and its retries, shared with a verdict's, a recap's and a prompt suggestion's | `src/llm/classifier.rs` (`request_with_retries`) |
| Copilot's billing of the app's own requests | `src/llm/openai.rs` (`as_side_request`, `copilot_request_headers`) |
| The seam: `ReplySource::spawn_thread_title`, defaulting to none; the clearance a turn hands out | `src/stream/source.rs`, `src/llm/backend.rs` |
| The demo's title, and the prompt it never titles | `src/stream/dummy/title.rs`, `src/stream/dummy/mod.rs`, `src/stream/dummy/scenario.rs` |
| The title, its round and its epoch on `App`; a taken-back message's withdrawal; the title recorded and restored | `src/app/thread_title.rs`, `src/app/turn.rs` |
| The rollout record and its reader | `src/session.rs` (`thread_title_line`, `parse_thread_title`, `Rollout::title`, `Rollout::title_reach`) |
| Writing it, kept within reach of the end, and bringing it back | `src/tui/recorder.rs` (`end_with_title`), `src/tui/thread_title.rs` (`sync_rollout`), `src/tui/resume.rs`, `src/tui/bootstrap.rs`, `src/tui/switch.rs` (`carry_conversation`) |
| The title in `/resume`: the tail read and the name (pure) | `src/session.rs` (`TITLE_REACH`, `newest_title`, `SessionSummary::name`) |
| …the listing's read, while the row is on | `src/tui/resume.rs` (`Titles`, `title_in_tail`, `read_title`), `src/tui/worktree.rs` (`conversation_of`) |
| …the rows, the preview's session line, the search and the notices | `src/ui/resume_view.rs`, `src/app/resume.rs` (`matches_query`, `session_moved`), `src/ui/worktree_view.rs` |
| Asking, cancelling and applying at the boundary | `src/tui/thread_title.rs`, `src/tui/turn.rs`, `src/tui/stream.rs`, `src/tui/actions.rs`, `src/tui/event_loop.rs`, `src/tui/bootstrap.rs` |
| The label on the rule | `src/ui/live.rs` (`composer_rule_label`) |
| The setting | `src/settings.rs`, `src/tui/config.rs` |
| The smoke phase, and the suite's pin | `scripts/smoke/phases/184-threadtitle.sh`, `scripts/smoke/lib.sh` |

## Tests

- `thread_title::tests` — the request's window, cuts and escaping, the
  prompt's shape, the lenient parse and the cleaning, `same_title`.
- `llm::thread_title::tests` — the config, a side request's client, the
  retries and their window,
  never an unreachable host, an unreadable answer as no title; the clearance
  waiting for its prompt, refusing one never cleared, giving way to a
  cancel.
- `llm::openai::tests` — a side request going out as the agent's on
  Copilot.
- `llm::backend::tests` — the title on a thread and a channel of its own, a
  failure answering no title, a cancelled request answering nothing, a
  prompt a hook refused never sent, a title asked beside a turn going out
  once its prompt clears.
- `app::tests::thread_title` — rounds and epochs, a failure keeping the
  title, a same-but-recapitalized answer keeping it, the setting hiding it,
  an undone or refused message taking its title back; a resumed
  conversation's title restored, cleaned and carried by its next request, and
  the title recorded whatever the setting says.
- `session::tests` — the record's line, the newest winning, a file without
  one, and the record invisible to the transcript and the other sidecars and
  read by the one pass as by a pass of its own; the newest title's reach
  measured by that pass; the tail read naming the newest title past the
  records after it, stepping over the fragment a mid-file read starts in,
  taking only a title record and cleaning it as a resume does, and naming
  every fixture and mixed file as a resume names it; a session named by
  its title, else its first message.
- `cargo test --bin alter-zero recorder::` — a title appended once after its
  message and never creating a file, a rewrite writing the title the
  conversation has now, `/clear` starting untitled, an adopted title not
  written again, and a fork carrying it into its own file; the title the
  last line of each write that carries it (a new file's first, an append, a
  rewrite, a fork), written again by the write that would leave it out of
  reach and by no write before — the listing's tail read finding it after
  each — and an adopted title already out of reach written again.
- `cargo test --bin alter-zero resume::` — a listed session named by the
  title in its file's tail; a title line read when it starts right at the
  reach, not a byte further back; a file that can't be read naming
  nothing; `worktree::` — the browser's conversation by its title while
  titles show, by its first message otherwise.
- `app::tests::resume` — the search matching a title and what was asked; a
  move's notice naming the session by its title. `ui::tests::resume_view` —
  a titled session listed under its title in either density, an untitled
  one under its first message, and the transcript preview naming it as its
  row does.
- `stream::tests::title` — the demo's titles through the real parse, its
  answer on the channel, none for a cancelled request or a refused prompt;
  `stream::tests::source` — a backend that cannot name a conversation shows
  no title.
- `settings::tests` — the row, its default and its cycle.
- `ui::tests::live` — the chip on the rule, clipped with `…`, none without a
  title or with the setting off, the agent's label winning in its view;
  `ui::tests::agent` — the label's budget, and a cut on a space closing the
  word with the mark.
- `scripts/smoke.sh 184` — the title arriving before the reply in the
  running app, kept across a follow-up, renamed by a new subject, one rollout
  record per change, back on the rule after `--continue` and kept by a
  follow-up on its subject, gone after `/clear`; `/resume` listing the
  conversation under its title, found by its first message, and under its
  first message once the row is off; and carried into a new worktree by
  `/worktree`'s Continue, on the rule as it lands and in the copy's file.
