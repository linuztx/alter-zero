# The status spinner styles and the `/spinner` picker

The live status line opens with a **spinner** — the animated cells before the
shimmering verb (`⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (3s · ↓ 1.2k tokens · esc to
interrupt)`, `docs/screen/status-indicator.md`). The **`/spinner`** command — a
composer-replacing inline picker, the `/mascot` picker's twin — chooses among
ten, previews them **live**, and persists the choice across sessions — **per
working directory**, the `/mascot` picker's rule
(`docs/config/per-directory-state.md`). The **default is `gravity`**, a ball
hopping along its floor.

## The catalog

Each style is something that moves, drawn at the speed that thing moves at,
and the list runs from the slowest to the fastest:

| name | opens on | what moves | in time | pace |
| --- | --- | --- | --- | --- |
| `tide` | `▁▂▄▆▇▆▄▂` | a swell rolling along a line of bars | 3.4 s a crest | slow |
| `ripple` | `⣀⣀⣀⣈⣁⣀⣀⣀` | a drop on still water, its ring running out to both walls | 2.4 s a drop | slow |
| `helix` | `⠶⣉⣉⠶⠶⣉⣉⠶` | two strands winding round each other | 4 s a turn | slow |
| `wave` | `⠒⠉⠉⠒⠤⣀⣀⠤` | a line rolling down the track | 1.8 s a wavelength | steady |
| `gravity` | `⣤⣀⣀⣀⣀⣀⣀⣀` | a ball hopping along a floor, wall to wall (**the default**) | 3.2 s there and back, 0.8 s a hop | steady |
| `sparkle` | `·` | a star opening from a point to `✽` and closing again | 1.44 s a twinkle, 120 ms a frame | steady |
| `heartbeat` | `⠄ ⠤⡸⡤⠔⠢⠤` | a heart monitor's line, burning out behind its pen | 1.2 s a beat | steady |
| `comet` | `⠃     ⠠⠤` | a comet falling across, its tail burning out behind it | 0.77 s to cross, the next 1.06 s after it | fast |
| `orbit` | `⠊ ` | an arc chasing its own tail round a ring | 0.9 s a lap | fast |
| `bars` | `▁▁▁▁▁` | an equaliser, each bar on a beat of its own | 0.43 s to 0.69 s a beat | fast |

The catalog's **identity** — names, order, descriptions, the `from_name`
round-trip `spinner.json` reads back through — is the pure `app::Spinner`
enum (`Default` = `Gravity`). The list's *order* and the default are separate
things: the picker seats its highlight on the **active** style whatever its
row. Its **look** is `ui::spinner`'s, over the speeds and sizes `ui/theme.rs`
keeps beside every other styling decision (`SPINNER_*`).

### Speed is part of the design

The catalog before this one had nine shapes and very nearly one tempo: seven
of the nine looped in 1.2 s or less, so changing the spinner hardly changed
how the line *felt*. A shape carries a speed with it. A swell that crosses in
a second reads as a glitch, and a level meter that takes three reads as stuck.
So each speed was chosen with its shape, and the list is a scale of them.

Slow is not stuck, though. `tide`, `helix` and `wave` first took 1.4 times as
long (4.8 s a crest, 2.56 s a wavelength) and dragged beside a ball that lands
every 0.8 s. Even `tide` now lights the same cell again within four seconds.

`the_list_runs_from_slow_to_fast` holds the list to both by measuring the
rendered frames rather than trusting the constants: how many times a second one
cell of the style lights up, over a minute of the app's own 32 ms frames. It
runs from 0.3 (`tide`) and 0.4 (`ripple`) through 0.5 to 0.8 (`helix`, `wave`,
`gravity`, `sparkle`, `heartbeat`) to 1.8 (`bars`), and no style may come in
under the one above it.

Slow is not still, either. A spinner says the turn is alive, and one that holds
a shape for half a second says it hung, so none holds one for 300 ms
(`no_style_ever_stands_still`).

A list can't show a speed on a still page, and a search can't see one, so each
description says it in one of three words, `slow`, `steady` or `fast`, and
typing the word narrows the list to those styles.

### How a style is drawn

`ui::spinner::spinner_spans(spinner, elapsed)` is a pure function from the
turn's clock to one span a cell, the last ending in the space before the verb.
Under it each style is one function from milliseconds to cells, a cell being a
glyph and how **lit** it is, from 0 to 1, or no light at all where it is at
rest. All but the `sparkle`, which has a star for each size, draw on two things:

- **Dots** (`Canvas`): a row of braille cells, 2 × 4 dots each. Eight of them
  are sixteen dot columns by four dot rows inside one text row, which is what
  lets a ball *hop* and a line *roll* where a table of glyphs could only step.
  A cell is one glyph and so one colour, and takes the light of its brightest
  dot. A cell with no dots is a plain space: some fonts draw the blank braille
  glyph as eight hollow ones.
- **Bars** (`bar`): `▁` to `▇`, as lit as they are tall. There is no `█`,
  which would touch the row above.

What makes each one work:

- **`tide`** is one swell the length of the track, so a crest and a trough are
  always in view.
- **`ripple`** is a drop, its ring, and the water they cross. The drop falls for
  0.42 s, hanging and then dropping as a fall does. The ring sets out from where
  it lands and runs to both walls, sinking and dimming. The next drop is in the
  air by the time the last of the ring has gone: with the water left to settle
  first, nothing moved for over half a second of every drop.
- **`helix`** is a sine and its mirror, two dots in every column. They dim
  where they pass, and that is what puts one strand behind the other.
- **`wave`** is that sine alone. A wavelength is the whole track, so the end
  of the line meets its beginning.
- **`gravity`** lays a floor along the bottom dot row and hops a ball of 2 × 2
  dots along it, at one speed from wall to wall and on a parabola above the
  floor. **Four hops a round trip**, so the ball lands exactly as it meets each
  wall: a ratio that drifted read as random, a whole one reads as a rhythm. Its
  column goes to the *nearest* dot. Rounded down, as it first was, the ball
  spent 229 ms of every trip against the left wall and one against the right,
  so on screen it turned back a dot short. At rest its lower row is the floor's
  own, so it lands rather than hovers.
- **`sparkle`** is the star Claude Code opens its status line with: six sizes
  from a point to full bloom and back, both ends held for two frames
  (`·✢✲✶✻✽✽✻✶✲✢·`). It is lit all the way through, since what grows is the star
  itself. The third size is `✲` where Claude Code has `✳`, or `*` off a Mac:
  `✳` is an emoji too, which some systems draw as a coloured picture two
  columns wide (`no_star_is_an_emoji_as_well`), and an ASCII `*` rides high in
  its cell, so the star would jump.
- **`heartbeat`** is a heart monitor's line. The pen takes a dot column every
  75 ms, so one sweep is one beat, fifty a minute: a heart at rest. What it has
  drawn burns out behind it, and three columns are clear ahead of it, so a beat
  never runs into the one before. The spike is one dot wide and the only thing
  to reach the top row.
- **`comet`** has a head two dots deep, and no tail of its own: every column
  the head has passed burns out where it is, over ten of the head's steps. The
  next comet comes in while the last of that tail is leaving, so the track is
  never empty.
- **`orbit`** runs round the eight outer dots of two cells. Its arc stretches
  from two dots to six over one lap and gathers again over the next, which is
  what makes it chase rather than turn.
- **`bars`** gives every bar a beat, and a slower swell that makes some beats
  louder than others. The periods share no small multiple, so no two bars fall
  into step and the eye never finds the loop. Struck, a bar is up in a quarter
  of its beat and falls back over the rest, as a level meter's does. Climbing
  as slowly as it fell, it breathed.

Every clock is folded in **whole milliseconds** before it becomes a fraction
(`phase`, `ping_pong`, `hop`), so a way back retraces its way out dot for dot,
a loop closes without a seam, and a turn that has run for days still draws the
frames its first seconds did.

### Colour

A cell's colour is the **banner's wash** where it stands
(`header_gradient_at()`, the theme's accent → link, which the verb beside it
and every page title wear — `docs/rendering/theme.md`), going out with its
light to one faint ink, `spinner_ember_color()`, the palette's `ember`. Hue
says where a cell is, and in every style but the `sparkle` light says what is
moving, so they read as one family and follow `/theme`. The old catalog
painted five of its nine in plain white and grey.

- **What is at rest has no light to lose.** The floor under the ball and the
  water round the ripple wear the line's own dim, `status_detail_color()`, as
  the metrics after the verb do. The redrawn catalog first had the floor in the
  ember, which is 1.6:1 to 2.5:1 against the grounds the themes are made for
  where dim is 2.8:1 to 4.4:1: right for the last of a tail, and so faint for a
  floor that the ball hopped on nothing.
- The low part of a moving shape stays at `SPINNER_LOW_LIGHT` rather than
  going out: a trough, one strand passing behind the other, a bar between
  beats. Only what should fade away goes all the way down: the end of a tail,
  the line the pen drew a sweep ago.
- Nothing is bold. Bold smears dots into a blob, and in the terminal's own
  colours it brightens them.
- The `ansi` theme has no shades to blend, so there a cell steps between its
  colour and the bright-black. A style that moved by light alone could only
  blink there, so every one of them moves by **shape** as well.

### The rules every style keeps

`ui/tests/spinner.rs` pins them over the whole catalog:

- every frame is one width, eight cells at most, in single-width glyphs, so
  the verb never jitters or shears (`docs/rendering/table-streaming.md` *Wide
  glyphs*);
- nothing but dots, bars and spaces, and for the `sparkle` alone its stars: a
  spinner never opens the line with a mark that means something elsewhere, as
  two of the old styles did with a cell's `●` (`docs/architecture/tui-design.md`
  *Glyphs*). A star shut is the `·` that parts facts, but it stands at the head
  of the line with nothing before it to part;
- the wash, never bold, and lit all the way at some point, and in the `ansi`
  theme nothing but the terminal's own colours;
- never a blank frame, and never 300 ms on one shape;
- its place on the scale of speeds.

### Retired names

`blocks`, `dots`, `line` and `pulse` are gone. `comet` and `bars` are new
drawings under the names they had, while `gravity`, `wave` and `sparkle` are
what they were at a gentler pace, but that the wave rolls one way now instead
of there and back. A `spinner.json` that names a retired style still parses:
`Spinner::from_name` finds nothing, so that one value reads as absent while
every other entry stands (`a_retired_style_costs_only_its_own_choice`). The
directory then starts as a new one does (*Applying a selection*), from the
last choice made anywhere, or from the default if that names a retired style
too. No retired name maps to a new one: what was chosen was a look, and none
of these is it.

The redrawn catalog first kept `pulse`, as a breathing orb, and `dots`, as
three hopping in turn, and added a Newton's cradle, `cradle`. All three were
dropped for how they looked.

## The `/spinner` picker

On a terminal with room for the list, a gap and the sample status line — 74
columns over this catalog — the preview sits **beside** the list, the
`/theme` picker's layout (`docs/rendering/theme.md`):

```
────────────────────────────────────────────────────────────────────────────────
  Select spinner
  The status line's animation — saved for this directory

  ❯

    helix       ⠶⣉⣉⠶⠶⣉⣉⠶      Gravity
    wave        ⠒⠉⠉⠒⠤⣀⣀⠤      A ball on a steady hop, wall to wall
  → gravity     ⣤⣀⣀⣀⣀⣀⣀⣀ ✓
    sparkle     ·             ⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (0s · esc to interrupt)
    heartbeat   ⠄ ⠤⡸⡤⠔⠢⠤
    (5/10)

  ↑/↓ to navigate · Type to search · Enter to choose · Esc to cancel
────────────────────────────────────────────────────────────────────────────────
```

On a narrower one the same preview stacks under the list:

```
────────────────────────────────────────────────────────────
  Select spinner
  The status line's animation — saved for this directory

  ❯

    helix       ⠶⣉⣉⠶⠶⣉⣉⠶
    wave        ⠒⠉⠉⠒⠤⣀⣀⠤
  → gravity     ⣤⣀⣀⣀⣀⣀⣀⣀ ✓
    sparkle     ·
    heartbeat   ⠄ ⠤⡸⡤⠔⠢⠤
    (5/10)

  Gravity
  A ball on a steady hop, wall to wall

  ⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (0s · esc to interrupt)

  ↑/↓ to navigate · Type to search · Enter to choose · Esc …
────────────────────────────────────────────────────────────
```

Deliberately the `/theme` picker's layout — the picker family's page
(`docs/architecture/view-flow.md` *A picker's page*): a `Select spinner` title over a dim
line saying the choice is saved for this directory
(`docs/config/per-directory-state.md`), the same inline frame and `❯`
type-to-search (matching names *and* descriptions, so `slow` finds the slow
ones), the rows with the family's `→` and the bold name on the selection
under the `❯`, every other row indented under it, a five-row window around
the highlighted style over the `(n/total)` counter — where `↑`/`↓` rows
would come and go and move the frame as the selection walks the ten
styles — `/theme`'s caption over the preview (the style's name as a bold
title over its description in the frame's dim), and a hint led by the
navigation — plus the thing a spinner picker exists for: the page is
**live**.

- **Every row wears its own spinner.** The name column is sized to the
  widest name in the **whole catalog** plus `SPINNER_MENU_GAP` — never just
  the listed rows', so a search moves neither the spinners nor the preview
  beside them — and after it each row draws its style's frame through the
  same `spinner_spans` the status line uses, so the styles compare at a
  glance, each moving at its own speed. The session's current style carries the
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
  column (the widest row the catalog can paint, 26 columns: `heartbeat` over
  eight cells and the ✓), then `SPINNER_PREVIEW_GAP` (4,
  the `/theme` gap), then `SPINNER_PREVIEW_MIN_COLS` (44, the `/theme`
  sample's width: room for the sample line with a minute on its clock).
  That is 74 columns, so a standard 80-column terminal gets it, with a
  50-column preview column. Every description is short enough to read whole
  there (`a_standard_terminal_shows_every_caption_whole`). Under that the preview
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
- **The page never moves while it animates.** Styles differ in width (from
  one cell to eight) but every style is exactly one row, so neither the
  selection nor the clock changes the page height — the `/settings` always-emit rule, pinned by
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
The spinner column is sized off the whole catalog, not the three in view, so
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
- **Why is the drawing not on the enum, like `Mascot::art()`?** The mascot's
  art is *content* the banner colours; a spinner's shape, speed and light are
  its whole look. The enum knows nothing about glyphs, `ui::spinner` is the
  only mapping, and the speeds and sizes sit in `ui/theme.rs` where every
  other styling decision does.
- **Why are they drawn and not tabled?** `gravity` alone runs on two periods
  and `bars` on ten, so a table of frames would run to hundreds of entries and
  still quantise the motion to its step. Drawing from `elapsed` costs a few
  dozen dot writes a frame and keeps the phase coming from the boundary's
  clock and nothing else.
- **Why no plain-ASCII style any more?** `line` was there for a font with no
  braille. `tide` and `bars` are that now: they draw in Block Elements, which
  a terminal that shows the banner's mascot already has.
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
- `ui::spinner` (private) — `spinner_spans`, a function a style, the braille
  `Canvas` and the `bar` they draw with, and the motion curves (`phase`,
  `ping_pong`, `swell`, `breath`, `strike`, `hop`).
- `tui::spinner::Session::select_spinner`, `tui::config::{spinner_json_path,
  adopt_look, save_look}`.

## Tests

- `app/tests/spinner.rs` — the catalog (its ten styles in order, a pace word
  in every description that only ever gets faster down the list; gravity the
  default, of the enum and of a fresh `App`; distinct bare-word names,
  `from_name` round-trip), the per-directory persistence format (the round
  trip under the `spinner` key, the last-and-pinned rule, a retired name
  costing only its own choice and every kept one still found, the lenient
  parse that refuses the mascot key), the `/spinner` command opening the
  picker (listed beside `/mascot`), the animation-frame request while open,
  the preview clock counting from the open, the Ctrl+B hint blanked, and the
  whole key grammar (filter, a search for each pace, the wrapping ↑/↓ against
  the clamping jump keys, Enter/Space select, Esc/Ctrl+C, owns-every-key,
  mid-turn use leaving the turn untouched).
- `ui/tests/spinner.rs` — *The rules every style keeps* over the whole
  catalog, in every theme where a theme could break them; the speeds, measured
  off a minute of frames; each loop closing without a seam, a hundred thousand
  loops on as well; and what each style draws: the swell carried along, the
  drop and the ring it sends both ways over water in the line's dim, the
  strands' mirror, the line unbroken, the ball's exact frames at the walls and
  the apex over a whole floor in that same dim, as long against one wall as the
  other, the star's twelve frames and that none is an emoji, the pen's trace
  with the gap ahead of it, the comet's fall and its tail, the one arc and its
  length, the bars out of step and up faster than they come down.
- `ui/tests/status.rs` — the default line byte-identical to the gravity track
  at every phase (and opening with the ball on its floor), each style's first
  frame and its one separator space, and `render_live` wearing the session's
  style.
- `ui/tests/spinner_view.rs` — the framed page (rules, the title over its
  subtitle, search, five rows under the family's `→`, the counter, the
  captioned preview, hint) at a wide and a narrow width, the marker and
  indent, every row's live spinner, the preview beside the list on one column (an 80-column
  terminal included) and stacked under it after a gap on a narrow one, the
  one breakpoint with the sample whole at it, the preview and spinner columns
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
  (the ball on its floor, the helix's and the wave's braille cells) and the
  highlighted style previewing, ↑ moving the preview onto the wave, that
  preview moving between two captures with no turn running, a search for a
  pace, a filtered Enter switching the style with a toast and a
  `spinner.json` write, the very next turn's status line opening with the new
  style mid pre-stream pause, and a **second process against the same config
  home launching with it**.
- `scripts/smoke.sh` Phase 114 — the per-directory rule end to end, beside
  `/mascot` (`docs/screen/mascot.md` *Tests*): a style chosen in one directory is
  its own and the last, a new directory pins that last, a choice there never
  moves the first's, and a third directory takes the new last.
