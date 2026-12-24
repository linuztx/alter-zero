# The status spinner styles and the `/spinner` picker

The spinner is the small animation before the shimmering verb on the live
status line (`docs/screen/status-indicator.md`). A new session starts with
`gravity`. Its three bouncing dots leave five more columns for the verb and
metrics than the old eight-cell track. Open `/spinner` to compare the nine
styles live. Search by name, description or pace (`slow`, `steady`, `fast`).
The choice is saved per working directory (`docs/config/per-directory-state.md`).
The names, order and `spinner.json` keys stay the same.

## The catalog

| Name | Example | Motion | Full cycle |
| --- | --- | --- | --- |
| `comet` | `✦•······` | Steady sweep with a fading trail | 1,792 ms |
| `gravity` | `⠛⣤⣤` | Steady, staggered hops (default) | 1,920 ms |
| `wave` | `⠔⠊⠉⠑⠢⢄⣀⡠` | Slow ripple rolling right | 2,560 ms |
| `sparkle` | `✧` | Slow four-point bloom with a hold at each end | 2,304 ms |
| `dots` | `⠋` | Fast braille arc circling a cell | 768 ms |
| `blocks` | `▘` | Steady turn in the mascot's quadrant blocks | 1,536 ms |
| `pulse` | `◎` | Slow breath in place | 3,200 ms |
| `bars` | `▂▅▇` | Fast three-bar equalizer | 1,152 ms |
| `line` | `-` | Fast ASCII rotor for limited fonts | 640 ms |

The picker captions in `app::Spinner::description` name the pace so the
existing description search can find it. Artwork, geometry and timing live
in `ui::theme`. A cycle measures the visible motion. For example, one wave
crest crosses the row in 2.56 seconds. Counting a long sweep that covered
several wavelengths made the old wave look much faster than its period
suggested.

### Motion and colour

`ui::status::spinner_spans` derives every frame from elapsed time. The
32 ms draw clock samples the animation. A keypress, a delayed draw or a
faster stream cannot change its speed. The stepped styles hold a glyph
for at least three draw intervals. All styles use the active palette,
including the light and ANSI themes (`docs/rendering/theme.md`).

- **Gravity** gives each dot a 960 ms parabolic hop and an equal rest.
  Their peaks are 640 ms apart. The three heights use the top, middle and
  bottom pairs of braille rows. Colour follows the full curve from dim to
  the dot's place in the title gradient, even between changes of glyph.
- **Comet** crosses a dotted rail one cell every 128 ms. The previous
  positions form its tail, folding back into the head at either end.
- **Wave** samples two neighbouring dot columns per braille cell. Each
  160 ms shift advances the crest by one dot column. The colour travels
  with the crest and wraps with it.
- **Sparkle**, **dots**, **blocks** and **line** turn or bloom in a single
  cell, easing between the title gradient's ends over their own cycles.
  The four-point star holds its open and closed shapes. A block grows to a
  half before shrinking into the next corner.
- **Pulse** keeps a ring in place and eases from `pulse_dim` to the accent.
  It has its own period so the running tool bullet can keep its separate
  one-second blink (`docs/rendering/tool-pulse.md`).
- **Bars** stagger three copies of a level meter by a quarter cycle.
  Each bar takes its colour from its own height.

Every frame of a style has the same display width. Each glyph occupies one
column and the last span includes a single space before the verb. This keeps
the text, the picker's active mark and the preview aligned throughout a loop.

## The `/spinner` picker

On a terminal with room for the list, a gap and the sample status line — 72
columns over this catalog — the preview sits **beside** the list, the
`/theme` picker's layout (`docs/rendering/theme.md`):

```
────────────────────────────────────────────────────────────────────────────────
  Select spinner
  The status line's animation — saved for this directory

  ❯

    comet     ✦•······      Gravity
  → gravity   ⠛⣤⣤ ✓         Steady · Three staggered bounces
    wave      ⠔⠊⠉⠑⠢⢄⣀⡠
    sparkle   ·             ⠛⣤⣤ Hatching… (0s · esc to interrupt)
    dots      ⠋
    (2/9)

  ↑/↓ to navigate · Type to search · Enter to choose · Esc to cancel
────────────────────────────────────────────────────────────────────────────────
```

On a narrower one the same preview stacks under the list:

```
────────────────────────────────────────────────────────────
  Select spinner
  The status line's animation — saved for this directory

  ❯

    comet     ✦•······
  → gravity   ⠛⣤⣤ ✓
    wave      ⠔⠊⠉⠑⠢⢄⣀⡠
    sparkle   ·
    dots      ⠋
    (2/9)

  Gravity
  Steady · Three staggered bounces

  ⠛⣤⣤ Hatching… (0s · esc to interrupt)

  ↑/↓ to navigate · Type to search · Enter to choose · Esc …
────────────────────────────────────────────────────────────
```

Deliberately the `/theme` picker's layout — the picker family's page
(`docs/architecture/view-flow.md` *A picker's page*): a `Select spinner` title over a dim
line saying the choice is saved for this directory
(`docs/config/per-directory-state.md`), the same inline frame and `❯`
type-to-search (matching names *and* descriptions, so `braille` finds
`dots`), the rows with the family's `→` and the bold name on the selection
under the `❯`, every other row indented under it, a five-row window around
the highlighted style over the `(n/total)` counter — where `↑`/`↓` rows
would come and go and move the frame as the selection walks the nine
styles — `/theme`'s caption over the preview (the style's name as a bold
title over its description in the frame's dim), and a hint led by the
navigation — plus the thing a spinner picker exists for: the page is
**live**.

- **Every row wears its own spinner.** The name column is sized to the
  widest name in the **whole catalog** plus `SPINNER_MENU_GAP` — never just
  the listed rows', so a search moves neither the spinners nor the preview
  beside them — and after it each row draws its style's frame through the
  same `spinner_spans` the status line uses, so the nine styles compare at a
  glance, all turning at once. The session's current style carries the
  `/model` picker's green `✓` after its spinner, and the open seats the
  highlight on it.
- **The highlighted style previews as a whole status line** — a sample
  `TurnStatus` (a first turn's: the session's first status verb — its
  random pick, `App::first_status_verb` — no tokens yet, the verb walking on
  every 30 s like a real turn's — `docs/screen/status-indicator.md`)
  through `ui::styled_status_line`, the *same* renderer the strip's status
  row uses, so what the picker shows and what a turn shows can never
  disagree. Its elapsed is the frame clock **measured from the open**
  (`SpinnerPicker::opened_at`, `App::spinner_preview_elapsed`), so the line
  reads `0s` when the page appears and counts up while the user browses —
  a turn that just began, not a clock that has been running since launch —
  and the spinner's motion and the verb's shimmer take their phase from that
  same value exactly as a real turn's do.
- **Beside the list on a wide terminal, under it on a narrow one.** The
  preview sits beside the list once the terminal has room for the list
  column (the widest row the catalog can paint, 24 columns, since the comet
  and wave are eight cells wide), then `SPINNER_PREVIEW_GAP` (4,
  the `/theme` gap), then `SPINNER_PREVIEW_MIN_COLS` (44, the `/theme`
  sample's width: room for the sample line with a minute on its clock).
  That is 72 columns, so a standard 80-column terminal gets it, with a
  52-column preview column. Every description is short enough to read whole
  there: three were cut off at 80 columns when they first moved beside the
  list, so they were shortened
  (`a_standard_terminal_shows_every_caption_whole`). Under that the preview
  stacks under the list after a gap, inset two columns. There is one
  breakpoint, and the sample reads whole at it. The list column is a
  constant of the catalog, so neither ↑/↓ nor a search nor a tick moves the
  preview sideways. The layout is `ui::model_view::PreviewLayout`, the one
  `/theme` and `/mascot` lay their previews out with.
- **It animates with no turn running.** While the picker has matches the draw
  tick re-arms the 32 ms clock chain (codex's status-widget cadence) exactly
  as a turn's status line does (`ui::animation_frame_in`), and the frame
  clock it animates against is the one the boundary already injects every
  draw (`App::set_pulse`, `docs/rendering/tool-pulse.md`). The chain stops by
  itself on the first draw after the picker closes or the last match
  disappears. An empty result has no moving rows or preview. A running
  turn above it still animates, and a matching search restarts the preview.
- **The page never moves while it animates.** Every style is one,
  three or eight cells wide and exactly one row tall. Neither selection
  nor time changes the page height. This follows the `/settings` rule in
  `the_page_height_is_stable_across_selections_and_ticks`. Laid side by
  side the page is fifteen rows against the stacked page's twenty.

A search that matches **nothing** collapses to its essentials — the
placeholder (`No matching spinners`), one blank gap, the hint — because
there is no list, no caption and no preview to show; the `/mascot` picker's
rule, from the `/model` picker's `model_view_lines`.

Keys: ↑/↓ move, **wrapping at the ends** (the shared `wrap_step` grammar);
PageUp/PageDown/Home/End jump (clamping); printable keys filter (Backspace
pops, and a keystroke reseats the highlight on the first match); **Enter or
Space chooses and closes**; Esc clears the query first, then closes; Ctrl+C
closes. The picker owns every key while open (routed at the top of
`App::on_key`, before the composer's global Ctrl+C/Ctrl+O), pastes are
swallowed (nothing anyone pastes is a style name), and the running cell's
`(ctrl+b to run in background)` hint is blanked while it is open
(`App::background_hint_elapsed`, the rule every composer-replacing picker follows —
`/mascot` joins the list with it). It works **mid-turn** like `/mascot`: it
only replaces the composer, and the streaming strip keeps its rows above it
— which for this picker is the point, since the strip's status row is what
a switch changes, on the very next frame.

On a terminal too short for the page (fifteen rows beside the list, twenty
stacked) the picker builds the family's **compact** page instead
(`docs/architecture/view-flow.md` *A page that sheds rows before it flows*): the live
preview yields, caption and status line together, and three styles sit
between the reserved overflow slots, each still wearing its own live
spinner — under the header while it fits, then without it — so the search
line, the highlighted style and the hint stay on screen where
bottom-anchoring the whole page flowed them into scrollback.
The glyph column is sized off the whole catalog, not the three in view, so
it holds still as the window scrolls. On a terminal shorter still the
compact page sheds what is left one row at a time and never its search line
(`docs/architecture/view-flow.md` *Below the compact page*) — the `↑`/`↓` pair, the
rules, the rows down to the highlighted style, the hint — so the page fits
at every height and never flows; were it to, it would differ from its family
in one way, below.

### The flow is signed on the selection, not the rows

`docs/architecture/view-flow.md`'s one per-view choice: a page that changes only on a
keystroke signs its **rows**, so any edit re-flows; a page that **ticks**
between keystrokes must not, or every frame would purge-rebuild the whole
screen thirty times a second. The ↓ manager's details page was the one such
page; the `/spinner` picker is the second. So `ui::view_flow` signs it
`FlowSign::Frozen` on the picker's `(selected, query)`: were its page to
flow, a frame advancing the spinners would leave the signature alone (its
flowed top freezing in scrollback, which is what scrollback holds for
everything else anyway), while a keystroke that moved the highlight or
edited the search would re-sign it and the standard purge rebuild re-flow
the page. Since its rungs shed down to the search line the page fits every
terminal and the question does not come up —
`a_tick_never_churns_the_page` pins that a tick holds its height and flows
nothing at every height.

## Applying a selection

`Action::SelectSpinner(spinner)` — the pure side already moved `App::spinner`
and closed the picker; the boundary (`tui::spinner::Session::select_spinner`):

1. **persists** `{config_home}/spinner.json` — as **this working
   directory's** own choice *and* the last made anywhere, a read-modify-write
   over the file (`tui::config::save_look`, best-effort like every write
   there): the pure format is `app::SpinnerFile`, the `spinner.json` instance
   of the `app::LookFile` the two looks share — `config.json`'s
   per-directory rule, the same file shape `docs/screen/mascot.md` *Per directory*
   shows under the `spinner` key — and
2. raises the confirming `Spinner: {name}` toast.

Unlike a `/mascot` switch this needs **no purge rebuild**: the status line is
live-region-only — its per-frame spinner and shimmer colours never reach
scrollback (`docs/screen/status-indicator.md`) — so nothing committed has to be
redrawn. The strip's status row is built per frame for `App::spinner()`
(`ui::live` passes it to `styled_status_line`, for the main turn and for a
subagent session view's synthesized status alike), so a running turn wears
the new style from its next frame, and the next turn from its first.

At startup `tui::bootstrap` seeds `App::spinner` from `spinner.json` before
the first frame — the directory's own entry, or, launched in for the first
time, the last choice made anywhere, **pinned** as the directory's own right
then (`tui::config::adopt_look`); an absent or corrupt file keeps the default
gravity, never a startup failure — so the first turn's status line already
wears it.

## Design notes

- **Why a picker and not a `/settings` row?** A `/settings` row cycles a
  value you can't see until the next turn runs; the status line is the one
  thing in the TUI that only exists *while* something runs. A picker whose
  rows and preview animate is the only honest way to choose an animation.
- **Why `/spinner` and not `/status`?** `/status` reads as "show me the
  session's status" (the command Claude Code gives that name). The spinner
  is precisely the part being chosen.
- **Why are the frames in `ui/theme.rs` and not on the enum, like
  `Mascot::art()`?** The mascot's art is *content* the banner colours; a
  spinner's frames, cadence and colour rule are its whole look — pure
  styling, which this crate keeps in one file so a retheme touches one
  place. The enum knows nothing about glyphs, and `spinner_spans` is the
  only mapping.
- **Why one span per one-cell style?** The comet's per-cell spans exist so
  each cell can carry its own fade step. A one-glyph style has nothing to
  fade across. The final cell carries the separator in both cases.
- **Why not also restyle the `● Thinking…` header or the tool bullet?** They
  are not spinners: the header borrows the tool cell's bullet because it
  *means* the same thing (`docs/rendering/thinking-stream.md`), and both keep the
  crate's one meaning for `●`. What `/spinner` restyles is exactly the
  status line's opening animation, on both surfaces that draw one.

## API

- `app::Spinner` — the catalog (`ALL`, `name`, `description`, `from_name`),
  `Default` = `Gravity`.
- `app::SpinnerPicker` / `SpinnerRow` — the open picker's state (with
  `opened_at`, the preview clock's origin) and one derived row;
  `App::spinner()`, `set_spinner`, `open_spinner_picker`,
  `close_spinner_picker`, `spinner_rows`, `highlighted_spinner`,
  `spinner_preview_elapsed`, `on_key_spinner_picker`.
- `app::SpinnerFile` — the `spinner.json` format: `app::LookFile` over
  `app::Spinner` (`Look::KEY = "spinner"`), the `MascotFile` API under the
  other key (`docs/screen/mascot.md`).
- `ui::styled_status_line(status, verb, spinner, width)` — the status line in
  a given style; `status_line` / `status_line_with_verb` are its default
  (`gravity`) case.
- `ui::spinner_view` — `spinner_view_lines` (the page builder; its length is
  the reserved height, `docs/architecture/view-flow.md`), `spinner_picker_height`,
  `render_spinner_picker`; `ui::model_view::PreviewLayout` (over
  `SPINNER_PREVIEW_GAP` and `SPINNER_PREVIEW_MIN_COLS`) lays the preview
  beside the list or under it.
- `ui::wrap::{breath, hop}` supply the colour and bounce curves.
- `tui::spinner::Session::select_spinner`, `tui::config::{spinner_json_path,
  adopt_look, save_look}`.

## Tests

- `app/tests/spinner.rs` — the catalog (nine styles listed comet-first;
  gravity the default, of the enum and of a fresh `App`;
  distinct bare-word names, `from_name` round-trip), the per-directory
  persistence format (the round trip under the `spinner` key, the
  last-and-pinned rule, the lenient parse that refuses the mascot key),
  the `/spinner` command opening the picker (listed beside `/mascot`), the
  animation-frame request while open, the preview clock counting from the
  open, the Ctrl+B hint blanked, and the whole key grammar (filter, the
  wrapping ↑/↓ against the clamping jump keys, Enter/Space select, Esc/Ctrl+C,
  owns-every-key, mid-turn use leaving the turn untouched).
- `ui/tests/status.rs` covers the exact frame shapes, cycle lengths, widths,
  separator, staggered peaks, colour roles and loop continuity across all
  themes. The default and selected styles are exercised in live status rows.
- `ui/tests/spinner_view.rs` — the framed page (rules, the title over its
  subtitle, search, five rows under the family's `→`, the counter, the
  captioned preview, hint) at a wide and a narrow width, the marker and
  indent, every row's live glyph, the preview beside the list on one column (an 80-column
  terminal included) and stacked under it after a gap on a narrow one, the
  one breakpoint with the sample whole at it, the preview and glyph columns
  holding still through ↑/↓ and searches, the caption's bold title over its
  dim description and every caption whole at 80 columns, the rows and
  preview ticking with the clock, the preview following the selection, the
  stable height across selections *and* ticks, the active ✓ and its seat,
  the no-match collapse, no stacked blanks, width safety, the height
  contract, flow eligibility, and the tick-stable / keystroke-sensitive flow
  signature; the compact page and the rungs under it down to the search
  line.
- `scripts/smoke.sh` Phase 139 — the compact page on a 12-row terminal, and
  the search line on 7.
- `scripts/smoke.sh` Phase 110 — the picker end to end in a real terminal:
  open from the palette seated on the default gravity (its ✓ on a fresh
  config home) with the preview beside the list on 90 columns, the live rows
  (the bouncing trio and eight-cell wave), the default preview matching
  the selected row, ↑ moving the preview to the comet, its trail moving with
  no turn running, searching by pace and description, Enter switching the style with a toast and a `spinner.json` write, the very
  next turn's status line opening with the new style mid pre-stream pause, and
  a **second process against the same config home launching with it**.
- `scripts/smoke.sh` Phase 114 — the per-directory rule end to end, beside
  `/mascot` (`docs/screen/mascot.md` *Tests*): a style chosen in one directory is
  its own and the last, a new directory pins that last, a choice there never
  moves the first's, and a third directory takes the new last.
