# The status spinner styles and the `/spinner` picker

The live status line opens with a **spinner**, the small moving picture
before the shimmering verb (`⣤⣀⣀⣀⣀⣀⣀⣀ Hatching… (3s · ↓ 1.2k tokens · esc to
interrupt)`, `docs/screen/status-indicator.md`). The **`/spinner`** command,
the `/mascot` picker's twin, chooses among eleven styles, previews them
**live**, and persists the choice across sessions — **per working
directory**, the `/mascot` picker's rule
(`docs/config/per-directory-state.md`). The **default is `gravity`**, the ball
hopping along its braille track.

## The catalog

Each style is a small picture of one thing that really moves, at the pace it
really moves at. They are listed from the calmest to the quickest:

| name | what it draws | one cycle |
| --- | --- | --- |
| `tide` | a swell rolling along a row of block bars | 3.4 s |
| `ripple` | a drop landing on still water, and its ring running out | 2.8 s |
| `helix` | two strands of dots turning round each other | 4.0 s |
| `wave` | one line of dots rolling down the track | 1.8 s |
| `sparkle` | a star opening from a point to full bloom and closing | 1.4 s |
| `orbit` | a moon going round a planet that holds still | 2.4 s |
| `gravity` | a ball hopping along a track, wall to wall (**the default**) | 2.4 s trip, 0.6 s hop |
| `heartbeat` | a pulse traced across a monitor | 1.2 s |
| `comet` | a comet falling across, its tail burning out behind it | 1.1 s |
| `whirl` | an arc chasing its own tail round a ring two cells wide | 0.72 s a lap |
| `bars` | five block bars bouncing like a level meter's | 0.37 to 0.64 s a beat |

Three moments of each:

```
tide        ▁▂▄▅▆▅▄▂    ▃▂▁▂▄▅▆▅    ▆▅▃▂▁▂▄▅
ripple      ⣀⣀⣀⣈⣁⣀⣀⣀    ⣀⣀⡐⠑⠊⢂⣀⣀    ⡠⠤⣀⣀⣀⣀⠤⢄
helix       ⠶⣉⣉⠶⠶⣉⣉⠶    ⠶⠶⣉⣉⠶⠶⣉⣉    ⣉⠶⠶⣉⣉⠶⠶⣉
wave        ⠒⠉⠉⠒⠤⣀⣀⠤    ⣀⡠⠔⠊⠉⠑⠢⢄    ⠑⠢⢄⣀⡠⠔⠊⠉
sparkle     ·           ✲           ✽
orbit       ⠎⠶           ⠶ ⠉⠁        ⠶  ⠰
gravity     ⣤⣀⣀⣀⣀⣀⣀⣀    ⣀⣀⣛⣀⣀⣀⣀⣀    ⣀⣀⣀⣠⣄⣀⣀⣀
heartbeat   ⠤⠔ ⠸⡤⠔⠢⠤    ⠤⠔⠤⡸⡄ ⠢⠤    ⠠⠔⠤⡸⡤⠔⠢
comet       ⠉⠙⠶         ⠈⠉⠒⠒⠶⠆         ⠒⠒⠒⢤⣤
whirl       ⠊            ⡱          ⢎⡠
bars        ▁▅▂▄▄       ▁▄▁▂▃       ▂▂▁▅▄
```

The catalog's **identity** — names, order, descriptions, the `from_name`
round-trip `spinner.json` reads back through — is the pure `app::Spinner`
enum (`Default` = `Gravity`). The list's *order* and the default are separate
things: the picker seats its highlight on the **active** style whatever its
row. A style's **look** is styling, so its times, tables and sizes are in
`ui/theme.rs` beside every other styling decision (`SPINNER_*`), and
`ui::spinner::spinner_spans(spinner, elapsed)` draws the one from the other.

Every style keeps these rules, pinned by `ui/tests/spinner.rs`:

- Every frame is the **same width**, so the verb after it never jitters, and
  eight cells is the most a style may take, so the picker's sample line still
  reads whole beside the list on an 80-column terminal.
- It is drawn in **braille dots** or in the **lower block bars**, the
  `sparkle` alone in **stars**, all single-width (a wide glyph would shear
  the verb and the metrics after it, `docs/rendering/table-streaming.md`
  *Wide glyphs*). They are the spinners' own set of glyphs: none is a cell's
  bullet, the footer's gauge or a task's box
  (`docs/architecture/tui-design.md` *Glyphs*). An unlit cell is a plain
  space: some fonts draw the blank braille cell as eight hollow dots.
- It moves by **shape**, never by colour alone, so it still moves under the
  `ansi` theme, which can't blend. No style holds one shape for longer than
  300 ms.
- It is never **blank**, and never **dark** for longer than 200 ms: something
  brighter than what rests is always on the line or about to be. A longer
  rest reads as a turn that has stopped.
- Its cycle **closes without a seam**. Phases are worked out in whole
  milliseconds, so a turn hours long draws the very frames its first cycle
  did. (`bars` is the exception: its beats and their measure take seven
  weeks to line up again.)

### Pace

A spinner's time comes from the thing it draws. The first catalog's did not.
`gravity` aside, every style came round in 0.4 to 1.2 seconds whatever it
drew, six of them glyph tables stepped every 60 to 150 ms, so a breath ran as
hard as a comet and the whole page looked hurried.

Now each keeps the pace of what it draws, the list runs from the slowest to
the fastest, and every description names its style's pace in one word, slow,
steady or fast, so typing one of them in the picker lists the styles that
keep it.

`the_list_runs_from_the_slowest_style_to_the_fastest` holds the drawings to
all of that, off the frames themselves. Its ruler is **how often one cell
lights up**: the times what a cell shows (its ink by its light) climbs past
its own average, over a minute, at the middle cell of the picture.

| style | a second | pace | why it takes the time it takes |
| --- | --- | --- | --- |
| `tide` | 0.30 | slow | one crest crosses the line a cycle, and the bars slide rather than step |
| `ripple` | 0.37 | slow | one drop at a time, and the ring needs the time to reach the walls |
| `helix` | 0.52 | slow | a whole turn in four seconds, slow enough to follow one strand by eye |
| `wave` | 0.57 | steady | one strand of the helix on its own, and over twice as quick |
| `sparkle` | 0.70 | steady | a twinkle, 120 ms a size, out and back |
| `orbit` | 0.83 | steady | Kepler's second law: it lingers far out and whips past close in |
| `gravity` | 0.83 | steady | four hops a round trip, so it lands exactly as it meets each wall |
| `heartbeat` | 0.85 | steady | fifty beats a minute, a heart at rest |
| `comet` | 0.95 | fast | across in three quarters of a second, the next one in as the tail leaves |
| `whirl` | 1.40 | fast | the smallest of them, so the quickest round |
| `bars` | 1.75 | fast | a level meter: it jumps at once and falls back slower |

The first ruler here counted the dots that changed from one draw to the next.
It misread thin things: a line of dots replaces every dot it has each time it
moves one along, so `wave` measured faster than `whirl`. What the eye follows
is a crest coming round, and that is what lighting up counts. By this ruler a
`helix` turning once in three seconds is quicker than the `wave`, and an
`orbit` of two seconds is quicker than `gravity`, so both take longer.

A new style takes its time from its subject the same way, and names its pace.

### Light

One rule, `ui::spinner::glow`, colours all eleven:

- what **rests** is dim (`status_detail_color()`): the ball's floor, the
  water, the planet;
- what **moves** wears the banner's wash, the theme's accent running into its
  link colour, by where it stands along the line (`header_gradient_at`,
  `docs/screen/header.md`), so the theme's accent rides the status line;
- a light **going out** fades from the wash to the palette's `ember` role
  first (`spinner_ember_color()`, `docs/rendering/theme.md`): the comet's
  tail and the whirl's, the trace behind the heartbeat's pen, a bar at its
  lowest. The ember is fainter than the dim, so a dying light is never taken
  for something at rest. The `ripple`'s ring is the exception. It is made of
  the water it runs on, so it fades to the water's dim; ending in the ember
  it was a hole in the water rather than a ring on it.

A part that dims without going out keeps three tenths of the wash
(`SPINNER_LOW_LIGHT`). On a fifth the bottom of a wave stood barely 2:1
against the backgrounds One Dark and Dracula are made for, and its one line
fell into pieces. A cell is one glyph and so one colour, and a frame is
one span a cell, the last ending in the separator space before the verb. None
is bold: dots and bars are dense already, and a synthesized bold blurs them.

### How each is drawn

Eight of them draw on a **braille track** (`ui::spinner::Track`): 2 × 4 dots
a cell, so eight cells are sixteen dot columns by four dot rows inside a
single text row. That is the resolution that lets a ball visibly *hop* and a
ring visibly *spread* where a table of glyphs could only step. `tide` and
`bars` stand **block bars** side by side (`ui::spinner::block_bars`), an
eighth of a cell a step, brighter the higher they stand, and never the full
block, which would touch the row above. They also read in a font that has no
braille.

- **`tide`** is a raised cosine a line long, so a crest and a trough are
  always in view. It stops two eighths short of the cell's top, so it lies
  beside the verb rather than walling it off.
- **`ripple`** drops two dots from the top row, gathering speed, onto a dim
  line of water. The splash leaps as high as the drop fell from, and its ring
  runs outward both ways, sinking back into the water, and leaves the line at
  the walls instead of stopping there. Its run is timed from one landing to
  the next, so it is gone only a moment before the next drop appears: a ring
  that sank sooner left the water dark for two thirds of a second.
- **`helix`** puts a dot of each strand on every dot column, each the other's
  mirror. They are brightest where they stand furthest apart and dimmest
  where they cross, which is what reads as depth.
- **`wave`** is one strand of the same shape, a wave as long as the track, so
  its end meets its beginning. It shines on the crest and is low in the
  trough.
- **`sparkle`** steps through six stars and back (`SPINNER_SPARKLE_STARS`),
  so the point and the full bloom are each held for two steps. What grows is
  the star: its light holds, in the accent the verb beside it begins in. The
  third star is `✲` and not the commoner `✳`, which is an emoji too: some
  terminals paint that one as a coloured picture two columns wide. The fifth,
  `✻`, is also what a finished turn's line opens on, dim and still
  (`docs/screen/status-indicator.md` *The mark*).
- **`orbit`** has its planet near one end of the path, as a sun sits at one
  focus of an ellipse. `SPINNER_ORBIT_STAY` is how long the moon keeps to
  each dot, the area between that dot and the planet: equal areas in equal
  times. Two fading dots follow it.
- **`gravity`** hops a ball two dots square along a dim floor. Horizontally
  it **ping-pongs** at constant speed with a hard reversal at each wall (one
  round trip per `SPINNER_GRAVITY_SWEEP`), its column the *nearest* dot:
  rounded down, as it was before, the ball stood at the left wall for 171 ms
  a trip and at the right one for a single one, so on screen it turned back a
  dot short. Vertically it follows a parabola, one hop per
  `SPINNER_GRAVITY_HOP`. At rest the ball's bottom row is the
  floor's, so it reads as landing rather than hovering; at the apex it sits
  whole in the top two dot rows. It wears the accent at the left wall and the
  link colour at the right, and the cell it sits in takes its colour.
- **`heartbeat`** draws `SPINNER_HEARTBEAT_TRACE` a dot column at a time:
  the small bump, the dip, the spike, the rounder bump. The spike is one dot
  wide and the only thing to reach the top row; with its fall as high as its
  rise it was a block. The line burns down behind the pen and three columns
  stay clear ahead of it, so it never runs into its own old trace.
- **`comet`** comes in high on the left and goes out low on the right, a dot
  column every 48 ms. The head is three columns two dots deep. Each column
  glows from the moment the head reaches it and burns out where it is, which
  is the tail. The next comet enters while the last one's tail is still
  burning, so the line is never bare.
- **`whirl`** stretches its arc from two dots of the ring's eight to six over
  one lap and gathers it in over the next. It never closes the ring, which
  would stand still. Its tail fades: in two cells lit alike it was hard to
  tell which way it turned.
- **`bars`** gives each bar a beat of its own under one longer measure, so
  no two move together and no bounce is quite the last one.

### What became of the first catalog

The first catalog had nine styles. `gravity` stayed, and touches both walls
now. Four were drawn again under their own names, so a `spinner.json` that
names one opens on the same thing drawn better:

| style | what it was | what it is |
| --- | --- | --- |
| `comet` | `(●•·   )` sweeping between two brackets in 0.8 s, its `●` a cell's bullet everywhere else | one that falls across and burns out |
| `wave` | one wave rushing by three times in 1.7 s, then back the way it came | one you can follow, always rolling the same way |
| `sparkle` | a star from a point to full bloom, an emoji (`✳`) among its sizes | the same without the emoji, resting a moment at both ends |
| `bars` | one bar running up and down in 0.84 s | five of them, each on its own beat |

Four are gone:

| style | why it left |
| --- | --- |
| `dots` | `⠋ ⠙ ⠹ ⠸`, the stock spinner of command-line tools everywhere; `whirl` is nearly as small and draws something |
| `blocks` | `▙ ▛ ▜ ▟`, one glyph jerking a quarter turn every 150 ms |
| `pulse` | a `●` breathing by colour alone: a cell's bullet again, and quite still under `ansi` |
| `line` | `\| / - \`, ASCII beside a page of braille and block art; a font with no braille still has `tide` and `bars` |

Three more were drawn for this catalog and dropped before it shipped. A
**Newton's cradle** and an **orb filling and letting go** did what they were
meant to and still looked like dots shuffling about: at four dots high there
is no string to hang a ball from and no room for a round thing to grow. A
**meteor** shedding embers one a column read as scattered specks; the comet's
unbroken tail reads as one body moving.

A `spinner.json` that names one of the four that are gone still opens. That
choice alone reads as none made: the directory takes the last style chosen
anywhere, and with none of those either, `gravity`. It isn't swapped for a
lookalike, because the choice was one of taste and `/spinner` is a few keys
away (`a_style_the_catalog_no_longer_holds_costs_only_its_own_choice`).

## The `/spinner` picker

On a terminal with room for the list, a gap and the sample status line — 74
columns over this catalog — the preview sits **beside** the list, the
`/theme` picker's layout (`docs/rendering/theme.md`):

```
────────────────────────────────────────────────────────────────────────────────
  Select spinner
  The status line's animation — saved for this directory

  ❯

    sparkle     ✽             Gravity
    orbit        ⠶ ⠈⠁         A ball hopping wall to wall at a steady pace
  → gravity     ⣀⣀⣀⣠⣄⣀⣀⣀ ✓
    heartbeat   ⠤⠔⠤⡸⡄ ⠢⠤      ⣀⣀⣀⣠⣄⣀⣀⣀ Hatching… (0s · esc to interrupt)
    comet         ⠒⠒⠒⠲⣤
    (7/11)

  ↑/↓ to navigate · Type to search · Enter to choose · Esc to cancel
────────────────────────────────────────────────────────────────────────────────
```

On a narrower one the same preview stacks under the list:

```
────────────────────────────────────────────────────────────
  Select spinner
  The status line's animation — saved for this directory

  ❯

    sparkle     ✽
    orbit        ⠶ ⠈⠁
  → gravity     ⣀⣀⣀⣠⣄⣀⣀⣀ ✓
    heartbeat   ⠤⠔⠤⡸⡄ ⠢⠤
    comet         ⠒⠒⠒⠲⣤
    (7/11)

  Gravity
  A ball hopping wall to wall at a steady pace

  ⣀⣀⣀⣠⣄⣀⣀⣀ Hatching… (0s · esc to interrupt)

  ↑/↓ to navigate · Type to search · Enter to choose · Esc …
────────────────────────────────────────────────────────────
```

Deliberately the `/theme` picker's layout — the picker family's page
(`docs/architecture/view-flow.md` *A picker's page*): a `Select spinner` title over a dim
line saying the choice is saved for this directory
(`docs/config/per-directory-state.md`), the same inline frame and `❯`
type-to-search (matching names *and* descriptions, so `fast` lists the
three quick styles), the rows with the family's `→` and the bold name on the selection
under the `❯`, every other row indented under it, a five-row window around
the highlighted style over the `(n/total)` counter — where `↑`/`↓` rows
would come and go and move the frame as the selection walks the eleven
styles — `/theme`'s caption over the preview (the style's name as a bold
title over its description in the frame's dim), and a hint led by the
navigation — plus the thing a spinner picker exists for: the page is
**live**.

- **Every row wears its own spinner.** The name column is sized to the
  widest name in the **whole catalog** plus `SPINNER_MENU_GAP` — never just
  the listed rows', so a search moves neither the spinners nor the preview
  beside them — and after it each row draws its style's frame through the
  same `spinner_spans` the status line uses, so the styles compare at a
  glance, each at its own pace. The session's current style carries the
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
  column (the widest row the catalog can paint, 26 columns: the longest name
  and an eight-cell spinner), then `SPINNER_PREVIEW_GAP` (4,
  the `/theme` gap), then `SPINNER_PREVIEW_MIN_COLS` (44, the `/theme`
  sample's width: room for the sample line with a minute on its clock).
  That is 74 columns, so a standard 80-column terminal gets it, with a
  50-column preview column. Every description is short enough to read whole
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
- **The page never moves while it animates.** Styles differ in width, from
  the sparkle's one cell to the wide ones' eight, but every style is exactly
  one row, so neither the selection nor the clock changes the page
  height — the `/settings` always-emit rule, pinned by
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
- **Why is the look in `ui/theme.rs` and not on the enum, like
  `Mascot::art()`?** The mascot's art is *content* the banner colours; a
  spinner's times, tables and light are its whole look — pure styling, which
  this crate keeps in one file so a retheme touches one place. The enum knows
  nothing about glyphs, and `spinner_spans` is the only mapping.
- **Why are the styles drawn and not tabled?** A glyph table quantises a
  motion to its own step, and most of these run on more than one clock (the
  ball's trip and its hop, five beats under a measure), so their tables would
  run to hundreds of entries. Drawing from `elapsed` costs a few dozen dot
  writes a frame and keeps every spinner pure: the phase comes from the
  boundary clock, nothing else. What is a table is a shape, not a frame:
  the sparkle's stars, the heartbeat's trace, the orbit's path.
- **Why four hops a round trip?** So the ball lands exactly as it reaches
  each wall. A bounce that drifts against the walls reads as random; a whole
  ratio reads as a rhythm.
- **Why does the wide end stay at eight cells?** The spinner is the head of
  a line whose words matter more. Eight cells is what the sample status line
  can spare beside the list at 80 columns, and a turn's own line on a narrow
  terminal has less.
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
- `ui::spinner` (private) — `spinner_spans`, one function a style, and what
  they share: the time helpers (`into_cycle`, `ping_pong`, `hop`, `swell`),
  `glow`, the braille `Track` and `block_bars`.
- `ui::spinner_view` — `spinner_view_lines` (the page builder; its length is
  the reserved height, `docs/architecture/view-flow.md`), `spinner_picker_height`,
  `render_spinner_picker`; `ui::model_view::PreviewLayout` (over
  `SPINNER_PREVIEW_GAP` and `SPINNER_PREVIEW_MIN_COLS`) lays the preview
  beside the list or under it.
- `tui::spinner::Session::select_spinner`, `tui::config::{spinner_json_path,
  adopt_look, save_look}`.

## Tests

- `app/tests/spinner.rs` — the catalog (its order, calmest first; one pace
  word in every description, and the search for each listing its styles;
  gravity the default, of the enum and of a fresh `App`; distinct bare-word
  names, `from_name` round-trip), the per-directory persistence format (the
  round trip under the `spinner` key, the last-and-pinned rule, the names
  that left and the ones redrawn under theirs, the lenient parse that refuses
  the mascot key), the `/spinner`
  command opening the picker (listed beside `/mascot`), the animation-frame
  request while open, the preview clock counting from the open, the Ctrl+B
  hint blanked, and the whole key grammar (filter, the wrapping ↑/↓ against
  the clamping jump keys, Enter/Space select, Esc/Ctrl+C, owns-every-key,
  mid-turn use leaving the turn untouched).
- `ui/tests/spinner.rs` — the rules every style keeps (one width in
  single-width glyphs, dots or bars alone and the sparkle's stars, none of
  them an emoji, never blank, never still or dark for long, the list slowest
  to fastest and each pace the one its description names, cycles without a
  seam, the full wash reached in every theme, the ANSI theme's inks), then
  what each one is a picture of: the tide's one-way roll, the ripple's fall
  and its ring that is never darker than the water, the helix's mirrored
  strands, the wave's unbroken line, the sparkle's stars out and back and
  never as dim as a finished turn's, the moon's stays, the gravity ball's
  exact frames at the walls, a quarter hop in and at the apex, its floor under
  every cell, its rest against either wall and its gradient, the heartbeat's
  gap and falling light, the comet's fall and its burning tail, the whirl's
  unbroken arc and its fading tail, the bars' quick rise and slow fall.
- `ui/tests/status.rs` — the default line byte-identical to the gravity track
  at every phase, every style opening the line one space before the verb, and
  `render_live` wearing the session's style.
- `ui/tests/spinner_view.rs` — the framed page (rules, the title over its
  subtitle, search, five rows under the family's `→`, the counter, the
  captioned preview, hint) at a wide and a narrow width, the marker and
  indent, every row's live glyphs, the preview beside the list on one column
  (an 80-column terminal included) and stacked under it after a gap on a
  narrow one, the one breakpoint with the sample whole at it, the preview and
  glyph columns holding still through ↑/↓ and searches, the caption's bold
  title over its dim description and every caption whole at 80 columns, the
  rows and preview ticking with the clock, the preview following the
  selection, the stable height across selections *and* ticks, the active ✓
  and its seat, the no-match collapse, no stacked blanks, width safety, the
  height contract, flow eligibility, and the tick-stable /
  keystroke-sensitive flow signature; the compact page and the rungs under it
  down to the search line.
- `scripts/smoke.sh` Phase 139 — the compact page on a 12-row terminal, and
  the search line on 7.
- `scripts/smoke.sh` Phase 110 — the picker end to end in a real terminal:
  open from the palette seated on the default gravity (its ✓ on a fresh
  config home) with the preview beside the list on 90 columns, the live rows
  (the ball on its floor, the sparkle without one) and the track previewing,
  four ↑ moving the preview onto the helix, that preview turning between two
  captures with no turn running, `fast` narrowing the list to the three quick
  styles, Enter switching the style with a toast and a `spinner.json` write,
  the very next turn's status line opening with the new style mid pre-stream
  pause, and a **second process against the same config home launching with
  it**.
- `scripts/smoke.sh` Phase 114 — the per-directory rule end to end, beside
  `/mascot` (`docs/screen/mascot.md` *Tests*): a style chosen in one directory is
  its own and the last, a new directory pins that last, a choice there never
  moves the first's, and a third directory takes the new last.
