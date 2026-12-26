# The banner mascot and the `/mascot` picker

The startup banner draws a small block-character **mascot** beside the session
metadata (see `docs/screen/header.md` for the banner itself). The mascot is chosen
with the **`/mascot`** command — the eighth composer-replacing inline picker —
and the choice persists across sessions, **per working directory**
(`docs/config/per-directory-state.md`): the repo that wears the gem beside the
scratch directory that wears the hatchling.

## The catalog

Six mascots, each three rows of single-width quadrant/half-block glyphs:

| name      | creature                                |
| --------- | --------------------------------------- |
| `crest`   | a crested hatchling (the default)       |
| `bloom`   | a round creature in full bloom          |
| `sprout`  | a seedling pushing up its first leaf    |
| `twin`    | two tufted ears over one shared grin    |
| `skiter`  | a many-legged skitterer                 |
| `gem`     | a cut gem                               |

The art lives on the pure `app::Mascot` enum (`name()`, `description()`,
`art()`, `art_width()`, `Mascot::ALL`); every row is single-width (a wide
emoji/CJK glyph would shear the rows after it — `docs/rendering/table-streaming.md`
*Wide glyphs* — and the catalog tests pin it). The mascot wears the banner's
own accent → link gradient (`header_gradient_start()` →
`header_gradient_end()` — the theme's, `docs/rendering/theme.md`), keyed by display
column across the art block's width.

Each mascot also **moves** — a repertoire of forty moves or so (the gem's
twenty-eight): it blinks, glances, winks and stares, bounces and wiggles
and peeks, sneezes, and has moves of its own (the crest flares its frill,
the sprout unfurls a leaf, the gem twinkles) — while the conversation under
the banner is empty, and in the picker's preview. Once a round, about every
three minutes, it makes each of its four to six **big moves**, on the
scale of its entrance (the crest marches off and back, the gem shoots off
as a star). On a launch it **arrives** first, each mascot its own
way — the crest rolls in as an egg and bursts out of it, the bloom pops
like popcorn, the sprout grows from a seed in a time-lapse, the twin comes
up ears first, the skitterer glitches in, the gem falls like a star. Over
that empty conversation it also keeps the user company: it watches what is
typed, naps when it is left alone, and starts awake at a key. The frames
live beside the art (`app/mascot_motion.rs`), each the rest art with one
part moved, or the whole of it moved half a cell — an entrance's and a big
move's aside — and all held to the same rules: the art's three rows, never
wider than it, single-width glyphs. A new mascot's art should leave a half-row free under
it or a half-column at its sides, or it will have nothing to bounce or lean
into. The whole design is `docs/screen/mascot-animation.md`.

## The `/mascot` picker

On a terminal with room for the list, a gap and the banner — 59 columns over
this catalog — the preview sits **beside** the list, the `/theme` picker's
layout (`docs/rendering/theme.md`):

```
────────────────────────────────────────────────────────────────────────────────
  Select mascot
  The startup banner's art — saved for this directory

  ❯ Search by name or description

  → crest ✓     Crest
    bloom       A crested hatchling flaring its frill
    sprout
    twin         ▙▄▙▄▟▄▟   Alter Zero (v0.18.0)
    skiter      ▝▜▄███▄▛▘  ~/alter-zero
    (1/6)         ▘▘ ▝▝    / commands  @ files  ? shortcuts

  ↑/↓ to navigate · Enter to choose · Esc to cancel
────────────────────────────────────────────────────────────────────────────────
```

On a narrower one the same preview stacks under the list:

```
──────────────────────────────────────────────────────
  Select mascot
  The startup banner's art — saved for this directory

  ❯ Search by name or description

  → crest ✓
    bloom
    sprout
    twin
    skiter
    (1/6)

  Crest
  A crested hatchling flaring its frill

   ▙▄▙▄▟▄▟   Alter Zero (v0.14.0)
  ▝▜▄███▄▛▘  ~/alter-zero
    ▘▘ ▝▝    / commands  @ files  ? shortcuts

  ↑/↓ to navigate · Enter to choose · Esc to cancel
──────────────────────────────────────────────────────
```

Deliberately the `/theme` picker's layout — the picker family's page
(`docs/architecture/view-flow.md` *A picker's page*): a `Select mascot` title over a dim
line saying the choice is saved for this directory
(`docs/config/per-directory-state.md`), the same inline frame and `❯`
search field, whose dim text says what typing there matches, names *and*
descriptions, the rows with the family's `→` and the bold name on the
selection under the `❯`, every other row indented under it, a five-row
window — so the six mascots window by one row — over the `(n/total)`
counter, and a hint led by the navigation
— around the one thing a mascot picker exists for: a **live banner
preview**. It is built by the *same* `ui::header` builder the startup banner
uses (`header_lines_for(app, mascot, width)`, at the preview column's width),
so what the picker shows and what Enter produces can never disagree — the
cwd, the version, the hint and the gradient all preview exactly. And it
**moves**: the preview is the banner in the pose the highlighted mascot's
animation is in now (`header_lines_posed` over `App::mascot_pose_for`), so
a mascot can be chosen for how it behaves, not only how it stands. It runs
on a clock of its own, started by the frame that first shows a mascot
under the highlight, so each one **makes its entrance and greets** as the
highlight lands on it — it arrives its own way, then a light, the move its
description names, a blink — and never moves in step with the banner above
it (`docs/screen/mascot-animation.md`). A frame changes cells inside the art block and
nothing else, so the page holds still around it. Over it
sits `/theme`'s caption: the mascot's name as a bold title (`Crest`) over
its description in the frame's dim.

- **Beside the list on a wide terminal, under it on a narrow one.** The
  preview sits beside the list once the terminal has room for the list
  column (the widest row the catalog can paint, 12 columns), then
  `MASCOT_PREVIEW_GAP` (4, the `/theme` gap), then `MASCOT_PREVIEW_MIN_COLS`
  (43: the banner keeps its art beside its title and its
  `/ commands  @ files  ? shortcuts` hint whole, 43 columns beside the
  widest art, and every caption reads whole, 37). That is 59 columns, so
  every standard terminal gets it. Under that the preview stacks under the list
  after a gap, inset two columns. There is one breakpoint, and at it every
  row of the banner reads as the startup banner draws it and every caption
  reads whole
  (`the_layout_switches_once_and_beside_the_list_the_banner_reads_whole`).
  The list column is a constant of the catalog, so neither ↑/↓ nor a search
  moves the preview sideways
  (`the_preview_column_holds_still_as_the_list_moves_and_filters`).
- **The frame never jumps.** The banner slot is padded to the tallest banner
  any mascot would draw at that width. Today's catalog is uniform, but the
  padding is what keeps that true of any mascot added later (the `/settings`
  always-emit rule). The `→ {name}` rows carry the `/model` picker's green
  `✓` on the session's current mascot, and the open seats the highlight on
  it.
- **One layout, three pickers.** `ui::model_view::PreviewLayout` lays the
  preview beside or under the list for `/theme`, `/mascot` and `/spinner`
  alike, over the shared header (`picker_header`), row head
  (`marked_row_head`), counter (`list_counter_line`) and caption
  (`caption_lines`).

Laid side by side the page is fifteen rows against the stacked page's
twenty-two.

A search that matches **nothing** collapses to its essentials — the
placeholder, one blank gap, the hint — because there is no list, no caption
and no banner to preview, and painting those slots as empty rows left a band
of blank lines mid-frame. It is the `/model` picker's placeholder rule
(`model_view_lines`), and the page is then exactly:

```
────────────────────────────────────────────────────────────────────────────────
  Select mascot
  The startup banner's art — saved for this directory

  ❯ ?

  No matching mascots

  Esc to clear
────────────────────────────────────────────────────────────────────────────────
```

Keys: ↑/↓ move, **wrapping at the ends** (the shared `wrap_step` grammar every
menu follows); PageUp/PageDown/Home/End jump (clamping); printable keys filter
(Backspace pops); **Enter or Space chooses and closes**; Esc clears the query
first, then closes; Ctrl+C closes. The hint names what they do now
(`model_view::choosing_hint`, shared with `/theme` and `/spinner`): no arrows
over a single match, no Enter over none, `Esc to clear` while anything is
typed. That typing searches is said by the field. The picker owns every key
while open (routed at the top of `App::on_key`, before the composer's global
Ctrl+C/Ctrl+O), and a paste goes into the search (`docs/input/paste.md`). It
works **mid-turn** like `/settings` — it only replaces the composer, and the
streaming strip keeps its rows above it.

On a terminal too short for the page (fifteen rows beside the list,
twenty-two stacked) the picker builds the family's **compact** page instead
(`docs/architecture/view-flow.md` *A page that sheds rows before it flows*): the preview
yields, caption and banner together, and three mascots sit between the
reserved overflow slots under the header — twelve rows, so a 12-row
terminal keeps the title too — then the same page without the header, so
the search line, the highlighted mascot and the hint stay on screen.

```
──────────────────────────────────────────────────────────
  ❯ Search by name or description

  → crest ✓
    bloom
    sprout
  ↓ 3 more below
  ↑/↓ to navigate · Enter to choose · Esc to cancel
──────────────────────────────────────────────────────────
```

Bottom-anchoring the whole page there kept the preview and flowed the search
line and the highlighted mascot into scrollback. `mascot_view_lines(app,
width, height)` builds the first page that fits (`first_page_that_fits`),
and on a terminal shorter than the compact page that page sheds what is left
one row at a time and never its search line (`docs/architecture/view-flow.md` *Below the
compact page*) — the `↑`/`↓` pair, the rules, the rows down to the
highlighted mascot, the hint — so nothing flows at any height, and the
cursor's seat finds the search line in the built page (`view_prompt_row`).

## Applying a selection

`Action::SelectMascot(mascot)` — the pure side already moved `App::mascot`
and closed the picker; the boundary (`tui::mascot::Session::select_mascot`):

1. **persists** `{config_home}/mascot.json` — as **this working
   directory's** own choice *and* the last made anywhere, a read-modify-write
   over the file (`tui::config::save_look`, best-effort like every write
   there): the pure format is `app::MascotFile`, the `mascot.json` instance
   of the `app::LookFile` the two looks share (*Per directory* below),
2. raises the confirming `Mascot: {name}` toast, and
3. **purge-rebuilds** (`repaint_active_view`): the banner is chrome at the
   *top of scrollback*, outside `history` (`docs/screen/header.md`), so the rebuild
   — which re-emits it via `ui::banner_tail` → `header_lines` — is the one
   way to redraw it. The switch is visible immediately, exactly like a
   resize's repaint; a mid-turn switch keeps the in-flight partial through
   the standard rebuild path (invariant 3).
4. **restarts the animation's clock**, so over an empty conversation the
   mascot just chosen arrives — its entrance — and greets: the sweep of
   light, its own move, a blink (`docs/screen/mascot-animation.md`).

At startup `tui::bootstrap` seeds `App::mascot` from `mascot.json` before the
first frame commits the header — the directory's own entry, or, launched in
for the first time, the last choice made anywhere, **pinned** as the
directory's own right then (`tui::config::adopt_look`); an absent or corrupt
file keeps the default, never a startup failure. The Ctrl+O transcript tops
itself with `header_lines` too, so it shows the switched mascot for free.

## Per directory

A mascot is a fact about a *project* as much as a `/model` choice is, so
`mascot.json` follows `config.json`'s rule (`docs/config/per-directory-state.md`):

```json
{
  "mascot": "sprout",
  "projects": {
    "/home/user/work/api": { "mascot": "bloom" }
  }
}
```

The top level is the **last** choice made anywhere — and exactly the
one-value file written before mascots were per directory, so an old file
still loads and seeds every directory. A directory launched in for the first
time takes the last and **pins** it as its own entry right then
(`LookFile::adopt`, written only when that changed), so a `/mascot` switch
in one terminal never moves the banner in another; a switch made in a
directory is that directory's entry *and* the new last (`LookFile::record`).
"A directory" is the process cwd exactly as every other per-directory file
keys it (`Session::cwd`, not the git root). The format is written once —
the generic `app::LookFile<T>` over the `app::Look` trait (`KEY`, `name`,
`from_name`), which `Mascot` and `Spinner` both implement — because the two
catalogs are twins by design; `MascotFile` is its `mascot` instance. The
`/theme` colours stay the user's: a theme is matched to the terminal, not to
a project.

## API

- `app::Mascot` — the catalog (`ALL`, `name`, `description`, `art`,
  `art_width`, `from_name`), `Default` = `Crest`.
- `app::MascotPicker` / `MascotRow` — the open picker's state and one derived
  row; `App::mascot()`, `set_mascot`, `open_mascot_picker`,
  `close_mascot_picker`, `mascot_rows`, `highlighted_mascot`,
  `on_key_mascot_picker`.
- `app::MascotFile` — the `mascot.json` format: `app::LookFile` over
  `app::Mascot` (`Look::KEY = "mascot"`) — `parse`/`to_json`, `project`,
  `choice_for`, `adopt`, `record`, over the `last` + `projects` fields.
- `app::MascotPose`, `Mascot::pose` / `pose_holds`, `App::mascot_pose_for` —
  the animation (`docs/screen/mascot-animation.md`).
- `ui::mascot_view` — `mascot_view_lines` (the page builder; its length is
  the reserved height, `docs/architecture/view-flow.md`), `mascot_picker_height`,
  `render_mascot_picker`; `ui::header::header_lines_posed` renders the
  preview (`header_lines_for`, the rest pose, sizes its slot),
  and `ui::model_view::PreviewLayout` (over `MASCOT_PREVIEW_GAP` and
  `MASCOT_PREVIEW_MIN_COLS`) lays it beside the list or under it.
- `tui::mascot::Session::select_mascot`, `tui::config::{mascot_json_path,
  adopt_look, save_look}`.

## Tests

- `app/tests/mascot.rs` — the catalog (six mascots, crest first,
  single-width art, `from_name` round-trip), the per-directory persistence
  format (the old one-value file as the last choice seeding every directory,
  an entry outranking it, `adopt`'s pin-once, `record`'s entry-and-last, the
  round trip whose no-entry shape is byte-for-byte the old file, the lenient
  parse that drops one unknown name and never the file), the
  `/mascot` command opening the picker, and the whole key grammar (filter,
  the wrapping ↑/↓ against the clamping jump keys, Enter/Space select,
  Esc/Ctrl+C, owns-every-key).
- `ui/tests/mascot_view.rs` — the framed page (rules, the title over its
  subtitle, search, five rows under the family's `→`, the counter, the
  captioned preview, hint) at a wide and a narrow width, the marker and
  indent, the preview beside the list on one column
  (an 80-column terminal included) and stacked under it after a gap on a
  narrow one, the one breakpoint with the whole banner, its hint included,
  and every caption kept at it, the preview column no wider than that
  needs, the preview column holding still through ↑/↓ and searches, the
  caption's bold title over its dim description and every caption whole at
  80 columns, the preview following the selection, the stable height, the
  active ✓ and its seat, the no-match placeholder, no stacked blanks, width
  safety, the height contract; the compact page (its shape, the window
  riding the selection, the whole page back once it fits, the cursor on its
  search line) and the rungs under it down to the search line, nothing
  flowing at any height.
- `ui/tests/header.rs` — the banner side (`docs/screen/header.md`).
- `app/tests/mascot_motion.rs` and the motion tests in the two files above —
  the animation (`docs/screen/mascot-animation.md`).
- `scripts/smoke.sh` Phase 139 — the side-by-side page fitting a 12-row
  terminal whole, and the search line on 7.
- `scripts/smoke.sh` Phase 86 — the picker end to end in a real terminal:
  open from the palette with the preview beside the list on 80 columns, the
  marker, caption and preview following ↓, filtered Enter switches the
  banner, the toast confirms, and a **second process against the same config
  home launches with the switched mascot** (persistence).
- `scripts/smoke.sh` Phase 114 — the per-directory rule end to end, for
  `/mascot` and `/spinner` together: two directories against one config
  home, a choice in the first recorded as its own and the last, the second's
  first launch pinning that last, a choice there never moving the first's
  banner, and a third directory taking the new last.
