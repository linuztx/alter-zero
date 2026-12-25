# /compact — summarize the conversation to free context

A port of codex's `/compact` (its local "Memento" compaction,
`codex-rs/core/src/compact.rs`): the command runs a special **summarization
turn** — the whole conversation plus a fixed handoff prompt goes to the model,
the streamed summary is captured (never rendered), and from then on the model's
context window is rebuilt as codex's *compacted history*: the most recent user
messages (token-budgeted) plus a `SUMMARY_PREFIX`-tagged bridge message carrying
the summary. The visible transcript is untouched — a cyan
`● Context compacted` cell marks the spot, exactly like codex's info cell.

```
❯ long conversation …
● …many turns of replies and tool calls…

⣀⣀⣛⣀⣀⣀⣀⣀ Compacting… (2s · ↑ 8.1k tokens · esc to interrupt)   ← the turn

● Context compacted                                            ← the marker
───────────────────────────────────────────────────────────────
❯
───────────────────────────────────────────────────────────────
```

A `/compact` turn is **not steerable** (`docs/input/queue.md`): its request is the
fixed handoff prompt over the context being summarized, not a conversation, so
a draft submitted while it runs queues as a follow-up turn — which is what it
was always going to be — instead of being folded into the summarization
request. When the conversation has had a `/goal`, the latest decision
follows the summary, including any changes made while it was being
written. The gauge includes that note (`docs/slash-commands/goal.md`).

## The append-only design (why history is never rewritten)

Codex keeps **two** histories: the TUI transcript stays intact while the
model-facing session history is replaced with the compacted shape (and the
rollout file records everything plus a `Compacted` item; resume derives the
working set from the newest such record). This TUI has **one**
`App::history` feeding the renderer, the recorder, the checkpoint keys, the
Esc-Esc backtrack, *and* the per-turn context derivation
(`context::context_messages`). Physically replacing it would lose the visible
transcript, force a rollout rewrite that drops the pre-compaction turns,
and invalidate every length-keyed checkpoint.

So compaction is **append-only**: `/compact`'s turn ends by *appending* a
`HistoryItem::Compaction { summary, timestamp }` marker, and the replacement
happens at **derivation time** — `context_messages` finds the *last* marker and
emits, in place of everything before it:

1. the pre-marker **typed user messages** (`Role::User` text only — images,
   tool records, shell transcripts, and notices drop, codex-parity; an MCP
   prompt's command keeps the text it loaded, `docs/extensions/mcp-prompts.md`)
   and the **hooks' added context** among them in its place (each hook note wrapped
   in a `<system-reminder>` — the summarizer is never sent one and no
   request makes it again, so this is where it survives;
   `docs/context/background-compaction.md` *The marker*), walked
   newest→oldest under a `COMPACT_USER_MESSAGE_MAX_TOKENS` (20 000) budget:
   whole messages are kept while they fit, the first overflowing one is
   **middle-truncated** to the remaining budget (codex's
   `truncate_middle_with_token_budget` — head + `…{n} tokens truncated…` +
   tail), then the selection is re-reversed to chronological order. Tokens are
   codex's `bytes/4` approximation (`approx_token_count`), not the
   estimator's seam — the walk runs at every turn start and must be O(len);
2. the **bridge**: `{SUMMARY_PREFIX}\n{summary}` as a user message (an empty
   summary becomes `(no summary available)`, codex's fallback — which a live
   compaction no longer reaches: the summarization turn runs on the agent
   loop, which asks again for a summary that came back empty, and a
   compaction that never gets one fails like any other, leaving the context
   as it was (`docs/llm/unfinished-replies.md`); the fallback still covers a
   marker recorded before that). The prefix is
   `prompts/compact_summary_prefix.md`, codex's shortened ("Another language
   model started to solve this problem…"), since every request after a
   compaction carries it. It says the tools' state can be read, not that
   nothing changed: the user edits files, a session is resumed days later, and
   a background compaction's agent works on while the summary is written;

then derives the items *after* the marker normally. A **background**
compaction's marker carries a count, `kept`: its summary leaves out the `kept`
items just before the marker — recorded while the summary was being written —
which derive normally too (`docs/context/background-compaction.md` *The marker*). At
`0` (`/compact`, and every rollout from before it) the summary covers
everything before the marker. Earlier markers (a second
`/compact`) sit before the last one and are skipped — only real `Role::User`
texts are collected, so a prior compaction's summary is structurally excluded
(codex needs an `is_summary_message` prefix check because its summaries are
user messages; ours live in the marker).

Everything downstream holds with zero remapping:

- the **recorder** sees a plain append (no rewrite, no transcript loss; the
  marker is a new `compaction` rollout line, `session.rs`);
- **checkpoints** stay valid — `after` counts only ever grow;
- **Esc-Esc backtrack** to a pre-compaction user message truncates the marker
  away and the context reverts to the full conversation — codex's
  rollback-past-compaction semantics for free;
- **`/resume`** parses the marker back and the derivation re-applies;
- **Ctrl+D** shows the compacted context automatically (it renders
  `context_messages` fresh);
- the **Ctrl+O transcript** shows the marker cell with the summary text under
  it (dim, indented) — unlike the inline cell, which is just the one line.

## The compact turn

`/compact` (palette description: codex's "summarize conversation to prevent
hitting the context limit") dispatches `Action::Compact` when idle with a
non-empty derivable context; mid-turn it is rejected with a
`COMPACT_BUSY_NOTICE` toast (the `/resume` pattern — codex also
disables it during a task), and with nothing to compact it toasts
`COMPACT_EMPTY_NOTICE`.

The loop's `Compact` arm is a sibling of `start_background_turn` — a turn with
no new user bubble:

- `App::begin_compact()` opens the status with **fixed** verbs
  (`COMPACT_VERB` "Compacting", which never rotates; the verb cursor does not
  move, so the walk through the status verbs is unaffected) plus an empty streaming buffer and an empty
  **`compact_buffer`** — the flag *and* the accumulator;
- the summarizer reads **the conversation only**
  (`docs/context/background-compaction.md` *What the summarizer reads*):
  `context::conversation_messages` derives the history as the request would,
  minus every `<system-reminder>` — no leading one (AGENTS.md, the skill and
  agent listings) and no hook `additionalContext` note, which is stored
  wrapped in one. Codex's summarization prompt, shortened
  (`prompts/compact_prompt.md`, "You are performing a CONTEXT CHECKPOINT
  COMPACTION…") is pushed onto it as a final user entry — necessary because
  the real backend ignores the bare `prompt` argument whenever the context is
  non-empty. The prompt is never recorded into history (codex-parity: it
  lives only in the request);
- the request runs on a **one-off tools-free backend** —
  `LlmBackend::configure(cfg, Some(COMPACT_SYSTEM_PROMPT), /*tools=*/false)`:
  the summarizer's **own** system prompt (`prompts/compact_system.md` — the
  messages are material to summarize, not instructions; don't continue the
  task), never the agent's persona, environment and scratchpad blocks, and no
  background-notice injection — so the model can only answer with text
  (codex sends the summarize request with no tools). Nothing is lost: the
  system prompt and a freshly rendered reminder ride every later request as
  they always do. And no cache is: a request without the tools never shared
  the agent's cached prefix. When no real backend is configured the session
  backend (the dummy) is used instead; `stream::turn_events` scripts a
  text-only summary for the compact prompt so the flow is drivable offline
  (and by `smoke.sh`).

  **"No real backend" means the session isn't talking to one** — the tracked
  `ModelSession::real_backend`, not "does a config resolve". Gating on a usable
  config instead was a bug: `ModelConfig::is_usable` only proves that a *key*
  resolved, so a configured provider with **no model selected** (the session
  therefore running the dummy, `active_model` = `dummy_model_name`) still built
  a real one-off backend and sent `POST /chat/completions` for a model that
  doesn't exist — `HTTP 400: dummy_model_name is not a valid model ID`, the
  turn resolving red with no marker cell. `smoke.sh` Phase 65 pins it, offline,
  with a provider whose base is the discard port;
- streamed `Chunk`s **divert** into `compact_buffer` (`App::push_chunk` checks
  the flag) — the streaming buffer stays empty, so the strip shows the status
  line only (no preview row, no scrollback commits) and the token tally still
  ticks; codex likewise never renders the summary;
- on `StreamDone`, `App::finish_compact()` takes the buffer, appends the
  `Compaction` marker, and clears the status with **no** `Done for Ns`
  summary; the loop commits the `● Context compacted` cell
  (`ui::compaction_lines`) and runs the normal `dispatch_after_turn` — a
  queued batch dispatches onto the freshly compacted context, and the
  turn-end checkpoint snapshots at the new (grown) length.

## Auto-compact + the context gauge

Codex also compacts **automatically** near the context limit; so do we — **in
the background, inside the running turn** (`docs/context/background-compaction.md`):
past a start line a summary is written while the agent keeps working, and it
is swapped in at a round top once the context reaches the **ceiling**, the
window less the larger of 15% and 16k (170k on a 200k window). That replaced
codex's 90%-of-window trigger, which only ever fired between turns, so a long
turn overflowed before it got the chance.

- **The window** comes from the provider's `/v1/models` record —
  `context_length` (OpenRouter and most aggregators) or
  `model_spec.availableContextTokens` (Venice) — parsed into
  `ModelEntry::context`, riding a `/model` selection and the startup
  capability probe, persisted in `config.json` beside the vision flag, and
  overridable (or supplied for a provider that reports none, and for the
  dummy) via `ALTER_ZERO_CONTEXT_WINDOW`. Unknown window → no gauge, no
  compaction on its own.
- **The gauge** shows at the right edge of the footer's model row whenever
  the window is known: a bar, then `{used}/{window} ({pct}%)` (e.g.
  `▰▱▱▱▱▱▱▱ 1.3k/160k (1%)` — both counts humanized by the summary's token
  formatter, the share a whole percent; `docs/screen/footer.md`).
  Showing the raw size beside the share is the divergence from codex, which
  prints the percentage alone: the absolute number is what tells you how much
  room a big paste or a long tool output just cost. `used` is kept in the
  provider's own count (`docs/context/token-estimate.md`): the last usage frame's
  `input` — its count of the re-sent context, tool schemas and framing
  included — plus the calibrated estimate of everything that joined since
  (the reply, a tool's output, the next message, read at the loop bottom
  so it shows before the next request), and across a mutation that count
  moved by the calibrated estimate of the change: after a compaction
  (codex's `recompute_token_usage`), a backtrack, a `/resume`, a `/clear`
  (→ 0 until the next message). A session that never sees a usage frame
  (the dummy) reads the estimate alone, the tool schemas' among it, which
  is also what the first request reads before its frame lands.
- **A subagent's session view gauges that agent, not the lead**
  (`docs/agents/agent-context-gauge.md`): `App::context_gauge` — the footer's one
  question — answers with the viewed agent's own context
  (`AgentRun::context_used`, the same rule, estimated from its transcript when
  a settle saw no frame) against the window of the model it runs on, while
  `context_used`/`context_window` stay compaction's inputs: compaction is a
  fact about the lead's conversation whatever is on screen.
- **An empty conversation reads a true zero.** The estimate returns 0 as soon
  as the derived context is empty — the *same* predicate `/compact` uses for
  `Nothing to compact`, so the footer and the command never disagree about
  whether anything is there. The system prompt and the standing AGENTS.md
  instructions do ride the next request, and the estimate counts them once a
  conversation exists, but they are session constants: a freshly booted
  session carries both and reads `0/1M`, so billing them to a *cleared*
  session made one state show two numbers, and the leftover-looking one
  (`139/1M` under a blank screen) read as conversation that hadn't really
  gone. `/clear` now lands exactly where a fresh session starts.
- **Compaction on its own** runs at the running turn's round tops and, between
  turns, at the loop bottom (`docs/context/background-compaction.md` *Between
  turns*): there, past the start line, a summary starts in the background
  instead of a `Compacting…` turn — a message sent meanwhile dispatches at
  once — and a summary held there lands, so the next turn starts compacted.
  Its cell reads `● Context compacted · 170k → 82k tokens · 47s ·
  background`. Two failed summaries in a cycle stop further starts until a
  compaction lands, so a provider refusing every summary is not asked again
  each round. The `/settings` **Auto compact** knob turns all of it off; the
  command by hand still works, and lets a background summary go for its own.

The marker cell's shrink clause (`· {before} → {after} tokens`) appears on
manual compactions too — `before` is the gauge when the compaction began (a
background summary's: when it is swapped in, the turn having kept working
while it was written), `after` the gauge once the marker landed — the last
count moved by the estimate of what the summary replaced, so the tool schemas
and framing that ride every request stay in it (`docs/context/token-estimate.md`);
both persist in the rollout (old files parse with the clause hidden). A
` · {elapsed}` clause follows the shrink (before the tag): how long the
summary took — the boundary's turn clock passed into `finish_compact`, or the
background worker's own — `format_elapsed`-humanized (`36s`, `1m 36s`),
recorded as `secs` on the marker and persisted beside the gauge counts
(0/absent on old rollouts hides it). The cell reads e.g. `● Context compacted
· 2.1k → 507 tokens · 36s`, with ` · background` closing one written in the
background, and ` · auto` one an older build's idle compaction turn wrote.

## Interrupts, errors, `/clear`

The swap-only-at-the-end rule is codex's: nothing mutates until the summary
fully streamed.

- **Esc mid-compact** takes the normal interrupt path: the backend is
  cancelled and `App::interrupt_turn` lands in `Kept` (a compact turn has no
  trailing user message, so `Undone` can't fire) with no partial (the
  streaming buffer is empty — the half-summary in `compact_buffer` is
  dropped), recording only the red `Conversation interrupted` notice. No
  marker is appended; the old context stands. A queued batch then dispatches
  on the *uncompacted* context — intended (the compaction didn't happen).
- **A backend error** rides `App::fail_stream` unchanged: the buffer is
  dropped, the red error notice lands, no marker.
- **`/clear` mid-compact** works because the compact turn lives in the loop's
  normal `inflight` slot: the Clear arm cancels the thread and swaps the
  channel, and `clear_conversation` also drops `compact_buffer`.

## Files

- `prompts/compact_prompt.md` / `prompts/compact_summary_prefix.md` — codex's
  prompts, shortened. Each keeps its opening words, which the offline demo and
  the smoke phases know it by, and the prefix file has **no** trailing newline
  (the bridge is `prefix + "\n" + summary`); `prompts/compact_system.md` — the
  summarizer's own system prompt.
- `src/context.rs` — the prompt consts, `approx_token_count`, the budget walk
  (`compacted_user_texts`), the bridge, the marker-aware
  `context_messages`, and `conversation_messages` (the summarizer's
  reminder-free input); all pure and unit-tested.
- `src/app/` — `HistoryItem::Compaction(Compaction)` (`types.rs`), `begin_compact` /
  `finish_compact` / the `push_chunk` diversion, the `/compact` command +
  busy/empty guards, `Action::Compact`.
- `src/session.rs` — the `compaction` rollout record (round-trips; old builds
  skip the unknown line, the established forward-compat contract).
- `src/ui/message.rs` — `compaction_lines` (inline cell) and the transcript arm
  (cell + dim summary body); a `conversation_lines` arm so resizes repaint it.
- `src/tui/` — the `Action::Compact` arm (`actions.rs`), the `StreamDone`
  compact branch (`stream.rs`), `Session::start_compact_turn` (`turn.rs`),
  `ModelSession::compact_backend` + its `real_backend` gate (`models.rs`) —
  which the background summary is written on too (`compaction.rs`,
  `docs/context/background-compaction.md`) — and the `ALTER_ZERO_CONTEXT_WINDOW`
  override (`config.rs`) with the window's seeding/persistence.
- `src/llm/models.rs` / `src/llm/settings.rs` — `ModelEntry::context`
  (`context_length` sniffing) and its `config.json` persistence.
- `src/stream/dummy/turns.rs` — the dummy's text-only compact script (the
  `compact` scenario; `docs/testing/dummy-backend.md`).

## Limitations

- No context-window-exceeded recovery *during* the summarize call: codex
  drops the oldest history item and retries on that provider error; our
  `ReplySource` seam has no such classification, so the turn fails with the
  provider's error notice once (ironically, the failure `/compact` exists to
  prevent). Retry the command after trimming by hand (`/clear`, backtrack).
- Codex's post-compact "Heads up: Long threads and multiple compactions…"
  warning cell is not ported — the marker cell is the whole record.
- The bridge re-tokenizes as `bytes/4`, not the app's token estimate — same
  approximation codex uses for the budget.
