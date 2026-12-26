# Textarea — a codex-style editable input

The input box used to be **append-only**: `App.input` was a `String` that only
ever grew at the end (`push`) or shrank at the end (`pop`). The cursor was
always at the end; Left/Right/Up/Down/Home/End/Delete did nothing. You could not
go back and fix a character in the middle of what you had typed.

This document describes the replacement: a focused port of the editing core of
openai/codex's `bottom_pane/textarea.rs` — a real cursor with insert/delete
*anywhere* and codex's movement model — captured as a small `textarea` module
(`src/textarea.rs`), plus the **readline set** on top (word motion, the kill
keys, the Ctrl-letter cursor keys — see *Terminal shortcuts* below). Codex's
vim mode, atomic `@mention` elements, emacs kill-ring/yank, password masking,
search highlights and configurable keymap system stay **out of scope**
(codex-specific; not ported).

## The model

```rust
pub struct TextArea {
    text: String,                              // the raw UTF-8 draft
    cursor: usize,                             // byte offset; always a grapheme boundary
    wrap_cache: RefCell<Option<WrapCache>>,    // cached wrapped rows, keyed on width
    preferred_col: Option<usize>,              // remembered column for vertical motion
    scroll: Cell<usize>,                       // the first row the field last showed
}
struct WrapCache { width: u16, rows: Option<Vec<Range<usize>>> }
```

The first four are codex's `TextArea` (minus the vim/element/kill-buffer/keymap
state); the last is the `TextAreaState` it keeps beside one.

- **`text` + `cursor`** — the cursor is a byte offset into `text`, kept on a
  grapheme-cluster boundary (so CJK, emoji-ZWJ sequences and combining marks
  move as one). Editing inserts/deletes *at the cursor*, not at the end. An edit
  can make one character of what stood either side of it: a letter typed before
  a combining accent, a joiner put between two emoji, the newline that kept
  them apart deleted. The cursor then goes after the whole of it (`dirty`). It
  used to stay inside, where the next Backspace took the letter and left its
  accent.
- **`wrap_cache`** — codex technique #5. Wrapping the input to visual rows is
  recomputed only when the width changes; every edit drops the rows and keeps
  the width. It stores byte ranges per visual row so the cursor can be mapped
  to a (row, col) and back. The cache is filled lazily by the render path
  (`wrapped_rows(width)`), so vertical motion can go by the field's rows
  without being told the terminal's width (see below).
- **`preferred_col`** — when you move up/down through lines of differing length,
  the column you *want* is remembered, so a short line in the middle does not
  permanently snap the cursor left. Any horizontal move or edit clears it.
- **`scroll`** — where the window over a draft taller than its field was left
  (*A draft taller than its field*, below).

## Wrapping: byte ranges, not strings

`ui::wrap_text` (used for the assistant's markdown) returns `Vec<String>` and
collapses runs of whitespace — fine for prose, wrong for an editor, and it loses
the byte offsets the cursor needs. The textarea instead wraps to **byte ranges**
(`wrap_rows(text, width) -> Vec<Range<usize>>`):

- Each range is the *displayed* slice of one visual row (`text[start..end]`),
  preserving the user's exact characters (spaces included).
- Greedy word-wrap, same shape as `ui::wrap_text`: explicit `'\n'`s are honoured
  (and a blank logical line is an empty range), a soft break consumes the run of
  spaces at the break point, and a word longer than the width is hard-broken on
  grapheme boundaries. Leading indentation is *shown* and wraps exactly like a
  word, and trailing spaces are shown while they fit, so the cursor after one is
  seen to move and no row — and no cursor column — ever grows wider than the
  field.
- **A space past the edge starts the next row.** The first trailing space with
  no room left breaks the row where the wrap would break before a word, and the
  spaces past it are dropped, as they would be there: the cursor waits at the
  start of an empty row, which is where the next word lands. They used to be
  drawn on that row as an indent, `·█`, and the word typed after them replaced
  it: the space moved the cursor to column 1, the next letter took its place,
  and the cursor stood still for a keystroke. Only the end of the draft gets
  that row, since only there is anything typed next: a pasted line that ends on
  a space right at the edge shows no empty row under it.
- **A space that carries a combining mark is no place to break.** The two are
  one character, and a row broken after the space opened the next one on the
  mark alone.
- Consecutive rows may have a byte *gap* between them — the whitespace consumed
  at a soft break — so the ranges are display ranges, not a strict tiling.
- **A tab is drawn as four columns and stays a tab.** ratatui paints nothing for
  one, so `display_rows` expands it (`columns::expand_tabs`, the same run a code
  block and a sent message show) and every width here counts it at that
  (`TAB_COLS`); a row breaks at it as at a space, and ←, → and Backspace take it
  whole. A short paste used to be flattened to one space a tab, because the
  caret drifted a column past the text for each: Go code or a Makefile lost its
  indentation on the way to the model, while the same paste past a thousand
  characters (`docs/input/paste.md`) kept it, and brought the drift back when
  ↑ recalled it.
- A row may fill every column of `width`, and the cursor at the end of such
  a row sits at `col == width`, one past it. *The edge of the field*, below, is
  about that cell.

What the draft becomes once sent keeps its spacing too: a user message, a
`!` shell header and the notices render through `ui::wrap_output` (word
boundaries, whitespace preserved, tabs expanded for display), so `a    b`
and a pasted line's indentation look in the bubble as they did in the box.
Only the assistant's markdown collapses runs of spaces, as markdown does.

codex's own `wrap_ranges` is built on the `textwrap` crate (Cow/​pointer math and
a `+1` sentinel byte for the end-of-text cursor). We don't depend on `textwrap`,
so this is a clean re-derivation of the same greedy algorithm, unit-tested from
scratch — minus the sentinel: the caret's own column, next, is what stands in
for it.

### The edge of the field

What a draft does when it reaches the right edge is decided in one place,
`ui::layout::text_field_width`: a field painted into `cells` columns wraps its
text at `cells − 2`. The two it keeps are the caret's own (`CURSOR_COLUMN`) and
an empty one past it (`FIELD_EDGE`). At 87 columns the composer's text has 83
of the 85 past its prompt:

```
───────────────────────────────────────────────────────────────────────────────────────
❯ lllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllll█
───────────────────────────────────────────────────────────────────────────────────────

───────────────────────────────────────────────────────────────────────────────────────
❯ lllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllll
  .█
───────────────────────────────────────────────────────────────────────────────────────
```

Three things follow. `ui::tests::live` holds each of them at every width, and
`smoke.sh` Phase 209 in a real terminal, typed and pasted:

- **The caret always has a cell of its own**, after the character it follows.
- **It is never in the terminal's last column.** With one column kept, the
  draft ran right up to the window's edge and the caret sat wedged in the last
  cell, on a row nothing more fitted: it read as text running out of the
  window.
- **Every character typed moves it on**, right along the row or down to the
  next one. The character with no room takes the caret to the next row with
  it, so the draft visibly turns the corner on the keystroke that does it.

A window of a few columns has no room for the prompt, a wide character and
those two cells. There the caret waits in the window's last column rather than
past it (`ui::cursor_position`), as it does in every page's field.

The other way out is codex's `+1` sentinel, which this textarea used to
re-derive: let the text fill the row, and seat the caret alone on an empty row
under it. That row reads as a newline nobody typed, and the box grows a row
for a character that hasn't come.

Every field that takes text sizes itself through the helper — the composer,
the ask modal's entries, Tab's amend field, `/secrets`' form and `/plugins`'
add page — so none of them can disagree.

A field of one row has nowhere to wrap, so it shows the end being typed
(`ui::layout::field_tail`) with the caret in the same cell of its own. That is
every search line (`/model`, `/settings`, `/theme`, `/login` and the rest,
`/resume`'s and Ctrl+R's), `/login`'s key, server address and access token, and
`/mcp`'s sign-in fields. They used to show the start: past the row's end a
search went on narrowing by words nobody could see, a pasted key stopped
growing under a caret parked on its last dot, and a mistake at the end of an
address was out of sight.

### Cursor ↔ (row, col)

- **cursor → (row, col)** (`cursor_row_col`): the row is the *last* wrapped row
  whose `start <= cursor`; the column is the display width of
  `text[row.start .. min(cursor, row.end)]` — `width` itself at the end of a
  row the wrap left exactly full, which is the caret's own column above.
  Preferring the later row at a shared boundary matches codex's
  `partition_point` rule, so a cursor sitting exactly at a hard-broken word's
  chunk boundary shows at the start of the next row; at a soft break the
  consumed space keeps the cursor before it on its own row.
- **(row, target_col) → cursor**: walk graphemes across the row accumulating
  display width until it exceeds `target_col`. Used by vertical motion. The
  last place in a row of a hard-broken word is its last character, since the
  byte after that one is the next row's head: aiming past the text there, ↓
  used to skip a row, and ↑ to move the caret to the start of its own.

### A draft taller than its field

The box grows with the draft until the region is as tall as the terminal; past
that `TextArea::scroll` says which rows it shows. The window stays where it was
and moves only as far as it takes to keep the caret in it and the field full —
codex's `effective_scroll`, over the row the field showed last. The caret
therefore walks through a text that stands still, and the text moves only once
the caret reaches an edge.

A field inside a page keeps the same window: the ask modal's entries
(`docs/tools/ask.md`) and the permission prompt's amend field
(`docs/tools/permissions.md`) take what the rest of their page leaves them, and
`ui::layout::field_rows` gives the renderer its rows and the caret its seat
among them at once.

The window used to be derived from the caret alone, which put the caret on the
field's last row from the moment the draft outgrew it: ↑ scrolled the text
under a caret that never moved, and a line in the middle of a long draft was
edited with everything after it out of sight.

## Movement

| Key | Method | Behaviour |
|-----|--------|-----------|
| ←/→ (Ctrl+B/Ctrl+F) | `move_left`/`move_right` | one **grapheme**; clears `preferred_col` (Ctrl+B only while nothing backgroundable runs — see below) |
| ↑/↓ (Ctrl+P/Ctrl+N) | `move_up`/`move_down` | across **wrapped visual rows**, one at a time, keeping `preferred_col`; by logical line before a first draw |
| Home/End (Ctrl+A/Ctrl+E) | `move_home`/`move_end` | start/end of the current **logical** line (between `'\n'`s) |
| Alt+B/Alt+F, Ctrl/Alt+←/→ | `move_word_left`/`move_word_right` | by **readline words** (runs of alphanumerics — `foo/bar.txt` is three stops); left lands at a word's start, right at its end (Emacs' `forward-word`) |
| Backspace (Ctrl+H) | `delete_backward` | delete the grapheme before the cursor |
| Delete | `delete_forward` | delete the grapheme at the cursor |
| char | `insert_char` | insert at the cursor |
| Ctrl+J / Alt+Enter / Shift+Enter | `insert_newline` | insert `'\n'` at the cursor (see `docs/input/shift-enter.md`) |

Vertical motion goes by the wrap cache **without a width argument** — exactly like
codex's `move_cursor_up`/`down`. The most recent render, which knows the width,
left it there, and it outlives an edit: an ↑ that arrives before the edit is
drawn goes by the rows as they will be. (It used to fall back to logical lines
until the next frame, so in a wrapped one-line draft that ↑ jumped to the very
start.) Before a first draw there is no width, and motion is by logical line.
This is what keeps `App::on_key` width-agnostic: the pure state machine never has
to know the terminal size.

Up/Down are *visual* (wrapped) while Home/End are *logical* — this is codex's
behaviour, kept for fidelity.

## Terminal shortcuts (the readline set)

The composer answers the shell's editing keys. Motion pairs the table above
already shows: **Ctrl+A/Ctrl+E** (line start/end), **Ctrl+B/Ctrl+F** (one
grapheme), **Ctrl+P/Ctrl+N** (row up/down), **Alt+B/Alt+F** and **Ctrl/Alt+←/→**
(word-wise). The kill keys delete *spans*:

| Key | Span | Notes |
|-----|------|-------|
| Ctrl+W | `prev_unix_word_boundary()..cursor` | the shell's unix-word-rubout: back over whitespace, then the whole non-whitespace run — `src/main.rs` goes as one word |
| Alt+Backspace / Ctrl+Backspace | `prev_word_boundary()..cursor` | readline's backward-kill-word — stops at punctuation, so the same path is three kills |
| Alt+D / Alt+Delete / Ctrl+Delete | `cursor..next_word_boundary()` | forward word kill |
| Ctrl+U | `cursor_line_start()..cursor` | kill to the logical line's start |
| Ctrl+K | `cursor..cursor_kill_end()` | kill to the logical line's end — *at* the end it takes the `'\n'` itself (Emacs' join), so it is never a dead key |

Three deliberate wrinkles:

- **The word class is readline's, not UAX#29's.** Unicode word segmentation
  joins `bar.txt` into one word (its `.`-between-letters rule); terminal muscle
  memory expects the dot to stop an Alt+B / Alt+Backspace. A "word" here is a
  run of alphanumerics, walked by grapheme so emoji/CJK still move whole.
- **The textarea exposes kill *targets*, not kill methods** (`prev_word_boundary`,
  `prev_unix_word_boundary`, `next_word_boundary`, `cursor_line_start`,
  `cursor_kill_end`): the composer must widen a span over any pasted
  `[Pasted Content N chars]` / `[Image #N]` placeholder it intersects before
  deleting (`App::kill_span` — a kill stays as atomic as Backspace on a
  placeholder, the swallowed pairs dropped and a killed image's temp file
  handed to the boundary; `docs/input/paste.md`, `docs/input/image-paste.md`). Every kill
  then re-derives the palette/`@`/`$` bands and the shell mode exactly like
  Backspace (`App::kill_and_refresh`).
- **Session keys own their combos first.** Ctrl+B is *move to background* while
  a backgroundable command or foreground agent group runs
  (`App::can_move_to_background`, `docs/tools/background.md`) and cursor-left the
  rest of the time; ↓ keeps its footer walk (the shell indicator, the agent
  roster) while Ctrl+N never walks — it is purely ↓'s editing half. Ctrl+P/N
  do drive an open palette/`@`/`$` band's selection, like the arrows.

The same set works in the permission prompt's Tab-amend field and the ask
modal's free-text entries (`App::edit_amend` — Ctrl+P/N are plain cursor keys
there, and Ctrl+B is always ←, since nothing backgroundable is actionable from
inside a modal). The Ctrl+R search line is its own key world and unchanged.

Two session-level keys moved to make room:

- **Shift+Tab** cycles the permission mode (was Ctrl+A) — Claude Code's own
  key for it, `docs/tools/permissions.md`; inside a `write`/`edit` permission prompt
  it still *is* option 2, and the option's label advertises `(shift+tab)`.
- **Ctrl+T** cycles the thinking mode (was Shift+Tab), `docs/llm/reasoning.md`.

(Ctrl+L stays deliberately unbound.)

## Integration

- **`App.input`** is a `TextArea` instead of a `String`. `on_key_conversation`
  routes editing/navigation keys to it; `Action::Submit` is `self.input.take()`
  (returns the text and resets the editor). The slash-command palette still keys
  off `command_query(self.input.text())` exactly as before — when the palette is
  open it intercepts ↑/↓/Tab/Enter/Esc, otherwise those drive the cursor.
- **`ui/live.rs` + `ui/layout.rs`** render from the textarea: `render_live`/`cursor_position` ask it
  for `wrapped_rows(width)`, `cursor_row_col(width)` and `scroll(width, height)`,
  so the drawn text and the hardware cursor can't disagree. `live_height` sizes
  the box from `input.row_count(width)`.

`main.rs` and `term.rs` are unchanged in shape: `live_height(&app.input, …)` and
`cursor_position(area, app)` keep their signatures (now reading through the
`TextArea`).

## What is intentionally *not* here (YAGNI / out of scope)

Vim mode, atomic `@mention` text elements, the emacs **kill-ring + `Ctrl+Y`
yank** (the kill keys delete; nothing is stashed for re-insertion), password
masking, render-only search highlights, and the runtime keymap-config system.
Each is a codex feature with no analogue in this app; adding any later is
additive and does not change the model above.
