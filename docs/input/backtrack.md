# Esc Esc — edit a previous message (backtrack)

A port of codex's **backtrack** feature (`tui/src/app_backtrack.rs`): pressing
**Esc** twice from an idle, empty composer steps back to a previous user
message, shows it highlighted in the transcript overlay, and — on Enter —
rewinds the conversation to just before that message and puts its text back in
the composer to edit and resend.

## The gesture

```
idle, empty composer, a previous user message exists:

  Esc            → primed: the footer's first row shows "esc again to edit previous message"
  Esc (again)    → the Ctrl+O transcript overlay opens as a *preview*, the last
                   user message highlighted (reversed video)
  Esc / ←        → step the highlight to the next-older user message (stops at the oldest)
  →              → step back toward the newest (stops at the newest)
  Enter          → confirm: drop the highlighted message and everything after it
                   from the conversation, close the overlay, repaint the truncated
                   conversation, and prefill the composer with the message's text
  q / Ctrl+O     → cancel: close the overlay, conversation untouched
```

Outside a preview, ← and → in the Ctrl+O view step between the transcript's
entries instead (`docs/rendering/transcript-navigation.md`); a preview keeps them for
the highlight, beginning one drops an entry step still waiting for its draw
(which would otherwise land after the scroll to the highlight and push it off
the page), and while it is up the first hint row names only the scroll keys,
since the row under it says what ← and → do there.

Priming is codex-faithful: **no timeout** (it persists until the second Esc or
any other key), and **any other key un-primes** — the next keypress just does
its normal job. The overlay preview can also be entered from an already-open
Ctrl+O view: pressing Esc there (idle, with a target) begins the preview in
place instead of closing the view — codex's Ctrl+T → Esc path. `q` and Ctrl+O
still close the overlay from the preview (that cancels it), and every scroll
key (↑/↓, PgUp/PgDn, Home/End) keeps working while previewing.

## What Esc means now (the precedence ladder)

Esc keeps every existing job, in the existing order — backtrack slots in
between "interrupt" and "quit":

1. an open `?` shortcuts band / slash palette / `@` file picker → dismiss it
2. empty `!` shell-mode composer → exit shell mode
3. a turn in flight → interrupt it (`docs/input/interrupt.md`); between
   turns, a `/recap` being written → stop it, whatever is in the composer
   (`docs/slash-commands/recap.md`)
4. **primed → open the backtrack preview; unprimed, empty composer with a
   previous user message → prime**
5. a typed draft → nothing (codex's composer only acts on Esc when empty;
   Ctrl+C is the composer-clear)
6. otherwise — empty composer, nothing to backtrack to → quit

The one deliberate divergence from codex: codex never quits on Esc, while our
idle Esc historically did. Esc still quits **on an empty composer with
nothing to backtrack to** — a fresh session, or right after `/clear` — so the
startup-screen behavior survives; once a user message exists, idle Esc means
"edit previous message", with a typed draft it does nothing, and quitting is
**Ctrl+C** (empty composer) or `/quit`, both long documented. The `?` shortcuts band reflects whichever is
true (`esc to quit` ↔ `esc esc to edit previous`).

## State

`App::backtrack` (a `Backtrack` struct, all pure state):

- `primed: bool` — the first Esc armed the gesture (codex's `primed`).
- `selected: Option<usize>` — `Some(i)` while the overlay preview is active:
  an index into the conversation's **user messages** (`Role::User` and
  `Role::UserGoal`, oldest = 0 — codex's `nth_user_message`). A goal cell
  recalls `/goal {objective}`, without its display heading, so an
  objective such as `/clear` stays data and a resubmission stays a goal.
  A rewind that cuts the note which stopped or edited a goal restates
  its current state (`docs/slash-commands/goal.md`). `Role::Shell` exec
  headers are user-*typed* but not user *prompts*; like codex, stepping skips
  them (they still get dropped if a truncation point precedes them).
- `scroll_pending: bool` — set when the preview opens or steps; the next
  overlay draw scrolls the highlight into view (codex's
  `scroll_chunk_into_view`), then clears it, so manual scrolling isn't fought
  with afterwards.

`toggle_tool_view` (any Ctrl+O / q / overlay-Esc close) and
`clear_conversation` (`/clear`) reset the whole struct — codex resets its
`BacktrackState` on overlay close and on Ctrl+L clear the same way.

## Confirm

`App::confirm_backtrack` (Enter while previewing):

1. finds the selected user message's position in `history` and **truncates
   the history there** — the selected message and everything after it (later
   replies, tool calls, summaries, shell cells) are dropped; everything
   before stays (codex's `trim_transcript_cells_to_nth_user`);
2. resets the backtrack state and returns to `View::Conversation`;
3. prefills the composer with the message's text via the same path as a ↑
   history recall (cursor at the end, palette/shell-mode re-derived).

The key arm returns `Action::ConfirmBacktrack` (a dedicated action, not
`ToggleToolView`), and the loop runs `exit_overlay` + a **purge rebuild**
(`Session::repaint_rewound`), which rebuilds the inline view **from the
truncated history** (invariant 3's repaint — truncation is just a shorter tail;
an empty result repaints like `/clear`), then resets the code to that point's
checkpoint behind it (`docs/sessions/checkpoint.md`). No scrollback commits
happen while the overlay
is up (invariant 4), so there is nothing stale to retract — the repaint *is*
the rewind. The submitted-input ↑ history is untouched (codex's cross-session
input history likewise survives a fork).

**Why a purge rebuild, not the ordinary overlay return.** Backtrack *shrinks*
history, so — like `/resume` (which replaces it) and every resize — the repaint
must **purge scrollback and clear the whole screen** before rebuilding
(invariant 3). The ordinary return only flushes queued commits beneath what is
already there: it would leave the dropped exchange lingering on screen and in
the terminal's own scrollback, clearing only on the next resize
— the "it's still there after I rewind" duplication bug. The purge makes the
rewound conversation the whole record, screen and scrollback alike. (This is the
one deliberate divergence from codex, whose post-fork scrollback keeps the
dropped cells; the duplication it caused here wasn't worth the parity.)

### What a rewind costs

A purge rebuild writes the whole conversation again, and it used to be felt:
the preview answered in a millisecond, and Enter then took a few hundred on a
fast machine and over two seconds on a small VPS. `examples/latency_probe.rs
--scenario rewind` times it on a resumed session of 60 exchanges (813 KB, code
in every reply, 120×40), from the key to the frame that shows it: on a fast
core, on 30% of one (a cgroup quota), and on a fast core whose terminal reads
1000 KB a second, as a slow SSH link does (`--link 1000`).

| | fast core | | 30% of a core | | 1000 KB/s | |
|---|---|---|---|---|---|---|
| | before | after | before | after | before | after |
| Enter to the rewound screen | 493 ms | 3.3 ms | 2251 ms | 3.7 ms | 2455 ms | 15 ms |
| a key typed right behind it | 1 ms | 133 ms | 1 ms | 403 ms | 1 ms | 1531 ms |
| the next Esc Esc | 747 ms | 1.1 ms | 3624 ms | 1.3 ms | 1375 ms | 16 ms |
| the loop's CPU, Enter to idle | 1226 ms | 129 ms | 1746 ms | 134 ms | 1964 ms | 138 ms |
| written | 1858 KB | 1436 KB | | | | |

The second row is where the rest of the work went: a key typed the moment the
screen is back waits for the scrollback to be rebuilt, where it used to follow
a screen that had itself waited longer. Four things changed:

- **The rows of the replies are kept.** The Ctrl+O page holds every item
  rendered (`docs/rendering/tool-view-performance.md`), and a reply's rows are
  the same there and inline. A rebuild copies them
  (`TranscriptCache::repaint_tail`) where it used to run the markdown and
  syntax highlighter over every reply again, on the loop. Items the page has
  not got to, and cells that fold differently inline, are rendered as before.
- **The page follows the cut.** A rewind only drops the end of the history, so
  the page drops the rows of what was dropped and keeps the rest. It used to
  start over, and the next Esc Esc rendered the conversation from its first
  message. `App::history_kept_since` says how much of the history an older
  generation still shares with this one: all of it up to the cut when one cut
  is all that lies between them, and nothing it can vouch for otherwise.
- **The end goes out first.** A terminal shows a frame once all of it has
  arrived, and the conversation's end is a few kilobytes of the megabyte. So
  the last screenful is a frame of its own, and the rebuild that brings the
  scrollback back follows it and changes nothing on the screen. A conversation
  under four screens (`REWIND_SCREENS_AT_ONCE`) is written once.
- **A blank carries no colour of its own.** Three quarters of the bytes were
  colour escapes, many of them there to colour the space between two words.
  A blank shows no ink, so a committed row gives it its neighbour's
  (`term::ink_blanks`), which every commit and every rebuild gains from: 23%
  fewer bytes here.

With checkpoints on, git's half dozen commands ran ahead of all this, 245 ms
on 30% of a core for this repository. They run on a thread behind the screen
now (`docs/sessions/checkpoint.md` *The reset runs behind the screen*).

An interrupt that undoes its message (`docs/input/interrupt.md`) is the same
cut from the other side, and takes the same path. `scripts/smoke.sh 222`
holds the two frames, the scrollback they leave and the reset behind them.

There is no backend session to fork: a `ReplySource` gets one prompt per turn
(`docs/architecture/design.md`), so truncating `App::history` *is* the whole rollback —
codex's `Op::ThreadRollback` round-trip has no equivalent here. A real
stateful backend would hook its own rewind into the same confirm.

Prefill restores attachments too (updated with `docs/context/context.md`): a
`[Pasted Content N chars]` placeholder was already expanded at submit time so
the full text comes back, and `[Image #N]` placeholders come back **backed** —
the message records its temp-PNG paths now, so the confirm re-keys them to the
restored placeholders (the interrupt-undo dance: any pairs backing a clobbered
draft are discarded first, and the dropped *later* user messages' orphaned
attachments are queued for temp-file deletion), codex's retained-local-images
re-attach.

## Rendering

- **Highlight** — `ui::transcript_lines` renders the selected user message's
  rows with `Modifier::REVERSED` patched over the normal dark user style
  (codex's `user_message_style().reversed()`); its timestamp line stays
  normal. The selection's line range comes from the same single walk
  (`transcript_selection`), so the highlight and the scroll target can't
  drift apart.
- **Scroll-into-view** — the pure `ui::backtrack_scroll` decides the new
  `tool_scroll` (only when `scroll_pending`): scroll up just enough to show
  the highlight's top, or down just enough to show its bottom, else stay put.
  `tui::view::Session::draw_tool_view` applies it before the settle/clamp.
- **Footer hint** — while primed, `esc again to edit previous message` takes
  the footer's model row (the search line's and the shell hint's place,
  `docs/screen/footer.md`) — the `esc` key cyan-bold like the search hints,
  the label dim (codex's `esc_backtrack_hint` footer). The workspace row stays
  under it, and it shows even with no session info injected, like the search
  line.
- **Overlay hints** — while previewing, the overlay's second key-hint row
  swaps to the backtrack hints (`esc/← to edit prev · → to edit next ·
  enter to edit message · q to cancel`), codex's highlighted-pager footer.
  Before a preview the same row already tells the truth about Esc: whenever
  idle Esc would *begin* the preview it reads `q/ctrl+o to quit   esc to
  edit prev` (`TOOL_VIEW_HINT_QUIT_EDIT`), and only when Esc genuinely
  closes the overlay — no target, a running turn, an agent session view, a
  modal waiting on the user, a conversation shown read-only — does the
  classic `q/esc/ctrl+o to quit` stand.
  Both the hint and the key
  arm guard on the one shared predicate `App::overlay_esc_backtracks`, so
  they can never disagree (the old always-`q/esc/ctrl+o` row promised a
  quit Esc didn't do — the reported "I pressed Esc to exit and got
  edit-previous-message").
- **Shortcuts band** — the `esc` entry is now three-way context-sensitive:
  `esc to interrupt` while a turn runs (as before), `esc esc to edit
  previous` when idle with a target, `esc to quit` when idle without one.

All the new styling lives in the `ui/theme.rs` consts block (`BACKTRACK_*`,
`TOOL_VIEW_HINT_BACKTRACK`), per the conventions.

## Edge cases

- **Non-empty composer**: Esc never primes (codex requires
  `composer_is_empty`) — and never quits either: with a typed draft idle Esc
  is a no-op, codex-style, so it can't throw typed work away.
- **Mid-turn**: `turn_active()` Esc still interrupts — priming requires idle
  (codex's `!is_task_running`). After the interrupt lands, the next Esc
  primes: Esc-Esc-Esc from a streaming turn is interrupt → prime → preview,
  exactly codex's chain. A queued backlog implies an active turn, so a
  preview can never coexist with pending dispatches.
- **No user messages** (fresh, `/clear`-ed, or errors/system notices only):
  nothing to target — Esc quits as it always did, and an overlay Esc just
  closes the overlay (codex posts "No previous message to edit."; we simply
  don't enter the mode).
- **A modal is open**: a tool-permission prompt or an `AskUserQuestion`
  question can be opened *over* by Ctrl+O/Ctrl+D (`docs/tools/permissions.md`), and
  a **background agent** can raise either with no turn running — so "idle"
  alone would let the overlay's Esc arm a preview whose Enter truncates
  history and prefills the very composer the modal has stashed, with a tool
  thread still parked on the gate. `overlay_esc_backtracks` therefore also
  requires `!App::modal_open()` — the one predicate `ui::region_is_modal` reads
  too — and the hint row follows it as always.
- **Shown read-only**: over the open-elsewhere notice the conversation is
  another process's (`docs/sessions/session-lock.md`), and Ctrl+O still opens
  its transcript. A rewind from there would cut it on screen, recall its
  message over the held draft, and queue the pictures of the messages after
  it for deletion while the holder still sends them, so
  `overlay_esc_backtracks` also requires the notice closed, and Esc closes
  the overlay back to it.
- **`/clear` and Ctrl+O reset**: both wipe the backtrack state; nothing
  survives a view toggle except via the explicit Esc re-entry.
- **Oldest/newest bounds**: stepping saturates at both ends (codex clamps the
  same way).

## Tests

Unit tests live beside the code they lock (`app::tests`, `ui::tests`):
priming/unpriming and the precedence ladder, preview open/step/clamp,
confirm's truncation + prefill + view flip, cancel paths (`q`, Ctrl+O),
`/clear` reset, overlay-Esc entry, the reversed highlight + selection range,
the scroll-into-view decision, the footer hint line and its `footer_rows`
slot, and the three-way shortcuts entry. `scripts/smoke.sh`'s backtrack phase
drives the real binary end-to-end: two exchanges, Esc-Esc, a step older,
Enter, then asserts the composer holds the first message, the second exchange
left the repainted screen, and a resubmitted turn still streams to its
summary (`Tinkered for …`, the third turn's).
