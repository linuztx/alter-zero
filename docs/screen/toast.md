# Transient toasts

A **toast** is a one-line, self-clearing status message shown just above the
input box — the ephemeral counterpart to a committed `Role::System` /
`Role::Error` scrollback message. It exists for confirmations and soft
rejections that the user should *see* but never wants to keep: running `/copy`,
switching a model, or being told a command is disabled mid-turn. Instead of
minting a permanent bulletpoint in the conversation, the app "just shows it
there" and fades it after a few seconds.

```
❯ Hi

(  ●•· ) Hatching… (1s · ↑ 1 tokens · esc to interrupt)

  Copied last message to clipboard          ← the toast (dim), auto-clears ~4s
───────────────────────────────────────────────────────────────
❯
───────────────────────────────────────────────────────────────
```

## What routes through a toast

| trigger | toast | kind |
| --- | --- | --- |
| `/copy` succeeds | `Copied last message to clipboard` | info |
| `/copy` with no reply yet | `No agent response to copy` | info |
| `/copy` clipboard write fails | `Copy failed: {reason}` | error |
| `/export` with an empty conversation | `Nothing to export` | info |
| `/archive` with nothing said yet | `Nothing to archive` | info |
| `/archive` answered Yes | `Conversation archived — restore it from /resume` | info |
| `/archive` refused, or its move failed | `Can't archive: {reason}` | error |
| `/model` switch succeeds | `Switched model to {id}` | info |
| `/model` switch with no key | `Can't switch to {id}: run /login to set {ENV}` | error |
| `/login` key saved | `Saved {ENV} — run /model to use {provider}` | info |
| `/login` write fails | `Couldn't write {path}: {e}` | error |
| `/recap` run mid-turn | `/recap is disabled while a task is in progress` | info |
| `/recap` without conversation text | `Nothing to recap` | info |
| `/recap` repeated during a request | `A recap is already in progress` | info |
| Message sent during a manual recap | `Recap cancelled when you sent a message` | info |
| Shell command during a manual recap | `Recap cancelled when you ran a shell command` | info |
| `/compact` during a manual recap | `Recap cancelled when you started /compact` | info |
| Follow-up during a manual recap | `Recap cancelled when a follow-up turn started` | info |
| Manual recap failed | `Recap failed: {reason} — {action}` | error |
| `/resume` run mid-turn | `/resume is disabled while a task is in progress` | info |
| `/goal clear` with no goal | `No goal to clear` | info |
| Start or resume a goal with Tools off | `Goals need tools. Turn on Tools in /settings` | info |
| Resume a goal whose budget ran out | `Goal token budget spent. Use /goal <objective> to start a new goal` | info |
| `/init` run mid-turn | `/init is disabled while a task is in progress` | info |
| `/compact` run mid-turn | `/compact is disabled while a task is in progress` | info |
| `/compact` with an empty context | `Nothing to compact` | info |

While a manual recap runs, the main conversation borrows this row for
`● Recapping…`. Its dim bullet switches every half second, using the running
tool's clock (`docs/rendering/tool-pulse.md`). Only the bullet changes.
A blank row separates the progress line from the box when space permits.
A toast replaces both rows and pauses the blink. When the toast expires,
progress returns if the request is still running. Hidden progress and
automatic recaps schedule no frames. Cancellation notices yield to any
other feedback from the new turn. A successful recap becomes a local
transcript cell (`docs/slash-commands/recap.md`).

For a failed `/recap`, the error toast distinguishes a provider filter,
a model refusal, an output or context limit and excessive reasoning.
The wording comes from `RecapError`. Provider messages can quote private
conversation text and never appear in this toast.

Successful goal changes have their own transcript cells
(`docs/slash-commands/goal.md`). Refusals still use a toast. An accepted
change dismisses a stale goal refusal immediately. Other toasts keep
their normal lifetime.

The original rows (`/copy`, `/model`, `/login`, `/resume`, and the retired
`/help`) were all committed as scrollback messages before this design; the
later `/init` and `/compact` rows were born as toasts. Either way they surface
as toasts and leave no trace in `history` (so they never appear in the Ctrl+O
transcript or a `/resume` rollout). Idle `/help` was the one exception: its
multi-line command list committed as a `Role::System` message, since it was
content to scroll. `/help` has since been removed — the palette lists every
command and what it does, with a `(n/total)` count. The multiline summary
from bare `/goal` uses `Role::Local` so the user can scroll back to it
without changing the next request (`docs/slash-commands/goal.md`).

## `/model` and `/login` now work mid-turn

`/resume` still blocks while a turn is active (it swaps the whole conversation —
racing the stream). But `/model` and `/login` only replace the composer with
their inline picker; they never touch the running turn. So they now **open
regardless of turn state** (the old `MODEL_BUSY_NOTICE` / `LOGIN_BUSY_NOTICE`
rejections are gone). Two consequences:

- **The running turn is unaffected.** It streams on its own background thread
  into its own channel. Selecting a model rebuilds `main.rs`'s
  `Box<dyn ReplySource>`, which only changes the backend used for the *next*
  turn — the in-flight thread keeps going.
- **The status line stays visible while the picker is open** (updated
  2026-08-08). "Only replace the composer" is literal: the `/model` and
  `/login` pickers (and `/settings`) reserve the streaming strip's rows above
  their own frame, so the running tool's live cell, the spinner, the timer —
  and any queued messages and the toast itself — keep their place while you
  browse. They used to own the entire live region (`render_live` returned
  early for them), which blanked the indicator for exactly as long as the
  picker was open: the reported bug, fixed the way the ↓ manager band's same
  bug was (`docs/llm/llm.md`, `docs/tools/background.md`,
  `docs/screen/status-indicator.md`).

Because a mid-turn model switch or key save must not split the streaming reply
in scrollback, their confirmations are **toasts**, not committed notices — the
same reason `/copy` is.

## The pure state (`app/mod.rs`)

Time is impure and stays out of the library, so `App` holds only *what* the
toast says, never *when* it dies:

```rust
pub enum ToastKind { Info, Error }
pub struct Toast { pub text: String, pub kind: ToastKind }
// App { … toast: Option<Toast> }
```

- `App::show_toast(text, kind)` — set (overwriting any current toast). It does
  **not** push to `history`: a toast is UI, not conversation.
- `App::clear_toast()` — drop it.
- `App::toast()` — the current toast, for the renderer.

`clear_conversation` (`/clear`) also drops the toast — a cleared slate shows
nothing lingering. `/archive` wipes the same way and raises its confirmation
after the wipe, so that toast is the one its new slate shows
(`docs/sessions/archive.md`).

The slash-command dispatch returns `Action::Toast(String)` for the palette's
soft rejections — the mid-turn busy notices (`/resume`, `/recap`, `/init`, `/compact`)
and the commands that find nothing to act on yet, including `/recap`'s
`Nothing to recap`, `/compact`'s `Nothing to compact`, `/export`'s `Nothing to export`, `/archive`'s
`Nothing to archive` and `/copy`'s `No agent response to copy`. The boundary shows every `Action::Toast` as an
info toast, so a pure-core rejection can never come out red. Every other
toast is raised by the boundary directly (it already owns the clipboard /
backend / `.env` I/O those confirm).

## The expiry (`main.rs`, the timestamp pattern)

Exactly like the status clock — the boundary keeps the impurity and the pure
core only ever sees the result. `main.rs` holds a `toast_deadline:
Option<Instant>`. Showing a toast (`present_toast`) sets `App::show_toast`, the
deadline to `now + TOAST_TTL` (**4 s**), and asks the frame scheduler for a draw
at the deadline:

```rust
app.show_toast(text, kind);
toast_deadline = Some(Instant::now() + TOAST_TTL);
frame.schedule_frame_in(TOAST_TTL);
```

The coalesced draw tick clears it when due, and **re-arms** while it is still
live — a later keystroke's frame can consume the pending deadline (the scheduler
keeps only the soonest), so without re-arming the clear could be dropped:

```rust
if let Some(dl) = toast_deadline {
    let now = Instant::now();
    if now >= dl { app.clear_toast(); toast_deadline = None; }
    else { frame.schedule_frame_in(dl - now); }   // keep a frame pending for the clear
}
```

This mirrors the `if app.turn_active() { schedule_frame_in(STATUS_FRAME_INTERVAL) }`
re-arm right beside it. No turn need be active for a toast to expire — the
scheduled frame fires on its own.

## The layout (`ui/footer.rs`)

The toast is a single row (truncated with `…` at the width, like the footer's
model row) pinned **at the bottom of the strip, directly above the box's top
rule** — below the status/gap and any queued messages when a turn streams, and
directly above the box when idle. `toast_rows(app)` reserves one row for
a toast, two for visible manual recap progress and zero otherwise. If the
strip has room for just one row, `fitted_toast_rows` drops the progress
gap. The reservation passes through `live_height` / `live_layout` / `input_box` /
`render_live_with_preview` / `cursor_position` beside `queued_rows` — the same
"rows above the box" the strip already grows by. Because it lives *above* the
box, showing/clearing it grows/shrinks the region from the top exactly as the
streaming strip and the queue already do (`ui::repin` re-anchors, no box jump).

Styling is centralized in `ui/theme.rs`: `TOAST_INDENT` (the two-space inset shared
with the footer/queue), `toast_color()` (dim, `tool_dim_color()`) for info, and
`toast_error_color()` for failures — see below.

## Info or error

A toast is quiet chrome: the info kind wears the footer's dim, and the error
kind stays nearly as quiet while still saying *failure* at a glance.

- **Info**: confirmations, and the soft rejections where nothing failed — a
  command that is disabled mid-turn or unavailable in this session, or one
  with nothing to act on yet (`No agent response to copy`, `Nothing to
  export`, `Nothing to archive`, `Nothing to compact`).
- **Error**: something the user asked for failed, or will not work the way
  they expect — a clipboard or file write, a key save, a sign-in, a refused
  model switch, resume or archive, a message an agent cannot take, an image pasted for
  a model that cannot see it, or a config file that would not parse
  (`hooks.json`, `trust.json`, `mcp.json`, a `SKILL.md`, an agent file).
  `docs/extensions/hooks.md` and `docs/config/project-config.md` make the config ones loud on
  purpose: a guard that silently failed to load reads as a guard that is
  running.

The error ink is **the theme's own red mixed a third of the way toward the
dim** (`TOAST_ERROR_DIM_MIX`, 0.35, through `lerp_color`). It keeps the red's
hue — the red channel still leads in every RGB theme — at roughly two-thirds of
its saturation, so a failed `/copy` still looks different from a successful
one without the toast becoming the loudest line on screen. On the default
Mocha theme `#F38BA8` becomes `#CA89A4`. The `ansi` theme's red is a named
terminal colour with no components to mix, so it keeps the terminal's own
`Red` (the normal-intensity one, not `LightRed`). The full red stays with
the error bullet, failed and rejected tool cells and the other committed
failures, which outlive a toast's four seconds. The `/skills` picker's
session-off note borrows the same ink.

Dimming the error kind all the way was considered and refused. A toast is
gone in four seconds, so its hue is the only at-a-glance difference between
`Copied last message to clipboard` and `Copy failed: …`, and the startup
config-parse toasts would blend into the dim chrome around them — the silent
failure those two docs were written against.
