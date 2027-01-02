# View flow — long inline-view content flows into scrollback

## The problem

The composer-replacing inline views draw a **content-driven framed body**: the
builder (`ui::mcp_view_lines`, `ui::hooks_view_lines`, `ui::config_review_lines`,
`ui::background_view_lines`) produces the whole page as lines — top rule,
title, content, hint, bottom rule — and the height helpers reserve
`lines.len()` rows, clamped to the terminal (`ui::layout::view_height`). The
paint was a plain top-aligned `Paragraph`, so a body taller than the terminal
silently **clipped at the bottom**: an `/mcp` tool-detail page with a long
description lost its parameter tail, its `Esc to go back` hint, and its bottom
rule — the frame just ran off the screen with no sign there was more.

An inline region cannot scroll internally the way a full-screen pager can — and
it shouldn't: this TUI's whole design is that finished content lives in the
**terminal's real scrollback**, where the terminal's own scrolling reads it
(the conversation streams there; the permission prompt displaces chat there
while it asks, `docs/tools/permissions.md`). So the fix presents the view's content
the same way the rest of the TUI presents everything: as text.

## The design

Two rules, both pure policy in `ui`, acted on by the boundary:

1. **A framed view body is bottom-anchored.** When the built lines outnumber
   the rows the region gives them, the paint shows the **last** rows —
   `ui::view_body_skip` decides how many top rows to skip — so the interactive
   tail (action rows, the hint, the bottom rule) is always on screen. The
   hidden-cursor seat (`menu_marker_seat`) subtracts the same skip, so the `❯`
   the cursor parks on is the one actually painted. A page with no painted
   `❯` — a detail view, an unconfigured `/mcp` list, a highlight the anchor
   scrolled off — seats just past its last text row, the closing hint (the
   overlays' `overlay_cursor_seat` rule; a framing rule is chrome and is
   skipped), and only a region too short to paint even the hint keeps the
   far corner.

2. **The skipped top flows into real scrollback.** When the page exceeds the
   rows its painted tail gets — the whole terminal for a framed view (the body
   is bottom-pinned by `view_split`, which squeezes the strip first), the
   strip's own slice for the strip — the hidden top rows are **committed above
   the live region**, exactly where they visually belong: scrollback ends with the
   page's top, the screen shows the page's tail, and the terminal's own
   scrolling reads the whole thing as one piece. `ui::view_flow` is the pure
   decision — which rows flow, and a **signature** identifying the flowed
   state (the flowed rows' text at this width/count, or — for a page that
   ticks — a stable key naming it; see below).

What the signature is computed from is the one per-view choice
(`ui::view_flow`'s `FlowSign`). A page that changes only on a **keystroke**
signs its **rows** — any edit to them re-signs, and the rebuild re-flows the
new ones. That is every page but the two that move on their own. The ↓
manager's **details** page live-tails a running shell, so its runtime and its
output box move between keystrokes — a frame a second for the runtime, one for
each piece of output (`ui::animation_frame_in`) — and the **streaming strip**
(`docs/architecture/strip-flow.md`) moves at a turn's 32 ms cadence. Signing such rows would purge-rebuild
the whole screen on every one of those frames, so each signs **what it is of**
(`FlowSign::Frozen`) — the shell the page describes, the call the strip shows —
and the flowed top **freezes**
where it was committed — a resize, a walk back to the list or a different
shell still re-signs it, because the row count and the width are hashed in
both regimes. The shell's end re-signs it too: nothing moves on its page from
then on, so the page signs its rows like any other, and the frozen
`Running for` is replaced. A frozen page must therefore keep its **height** while it flows:
the details page's output box, which grows with what a shell prints, stands at
its three-row minimum there. Frozen text is what scrollback holds for everything else on the
screen, and it is what the reported bug asked for: *"if it's not shown in the
terminal window just freeze it instead of removing the detail."*

The flowed rows are not history, so nothing may be left behind when they go
stale. The boundary (`tui::view`) keeps the signature of what it last flowed
(`Session::flowed_view`) and, on any mismatch — the page navigated, the search
narrowed, the menu closed, the terminal resized — answers with the standard
**purge rebuild** (`repaint_conversation` / `repaint_agent_view`): scrollback
is rebuilt from history with the *current* flow rows appended to the tail, or
with none when the view closed — the composer simply returns, and no stale
view text survives anywhere (the `/clear` machinery; `term::reflow`). While a
flow is active, scrollback **commits pause** (`Session::commits_allowed`, the
agent-session-view pattern): a cell committed between the flowed rows and the
region would tear the framed content in half, so it waits in history and the
flow-exit rebuild regenerates it. A reply in flight is written above the
flowed page as far as it has come, as in every purge
(`docs/architecture/flicker.md` *A rebuild writes the reply too*); what arrives
after that waits in the streaming buffer for the next one. An attempt whose
connection drops under the page takes the rows above it back
(`docs/llm/offline.md`, `smoke.sh` Phase 145).

The flow's tail contribution is capped like every rebuild write
(`RESIZE_REFLOW_MAX_ROWS`, keeping the rows nearest the region) so a
pathological page can't turn one navigation into an unbounded write.

## The frame hugs its content

Every framed inline view — the pickers, the menus, the pages, the ↓ manager
band and both modals — is a top rule, its content and a bottom rule, and
nothing else: no blank row under the opening rule and none over the closing
one. The rules *are* the frame's edge, so a padding row inside them says
nothing a rule does not already say, and on a view that shares the terminal
with the conversation above it, it is a row of that conversation pushed
into scrollback for nothing — two per page, on every page (the reported
waste: the `/model` picker opened on a blank row and closed on another).
Blank rows still separate the blocks *inside* a page — the search line from
the list, the list's counter from its detail, a description from the hint —
because there they say where one thing ends and the next begins.

```
────────────────────────────────────────────
  Select model
  Applies to this session and new ones in this directory
                                             (blocks keep their gaps…)
  ❯ cla

  → anthropic/claude-3-haiku    [openrouter]
    claude-opus-4-8-fast        [a0-venice] ✓
    (1/2)

    Anthropic: Claude 3 Haiku · 200k context

  ↑/↓ to navigate · Enter to select · Esc to clear
────────────────────────────────────────────  (…but nothing hugs a rule)
```

The cursor seats count from that edge: a picker's `❯` search line is found
in the built page (`view_prompt_row`) rather than pinned — under its header
on a page with room for one, straight under the top rule once a short
terminal's rungs have shed it (*Below the compact page*) — a page without one
seats its hidden cursor on the highlighted row, found the same way
(`menu_marker_seat`), `/login`'s device page, which has neither, on row 1
(`DEVICE_CURSOR_ROW`), and a permission
prompt's
options sit `PERMISSION_TAIL_ROWS` — gap, hint, rule — above the region's
bottom. The `/mcp` auth page's `URL >` field is **found** in the page the
paint builds rather than counted from the bottom, since the notes under it
wrap. Each view's tests walk its states through one shared assertion
(`assert_frame_hugs_content`), so a page that pads a rule fails its suite.

## A picker's page

The search-line pickers — `/model`, `/settings`, `/skills`, `/theme`,
`/mascot`, `/spinner`, `/logout` — and `/login`'s pages are one shape, so the eye finds
the same thing in the same place on every one (`model_view`'s
`picker_header`, `picker_page`, `marked_row_head`, `list_counter_line`):

```
────────────────────────────────────────────
  Settings                                   the title, the pages' dress
  Changes apply at once and are saved for …  what a choice changes, dim
                                             gap
  ❯ Search by name or description            the search line
                                             gap
  → Hide thinking        ✔ on                the window: `→` under the `❯`
    Verbose output       ◯ off
    …                                        (five rows; /model 7, /theme 10)
    (1/27)                                   the counter, under the names
                                             gap
  Hide thinking                              the highlighted row's detail,
   on (default)   off                        beside the list where it fits

  Hide the model's chain-of-thought …
                                             gap
  ↑/↓ to navigate · ←/→ or Enter/Space …     the hint
────────────────────────────────────────────
```

- **One `❯` per page, the search prompt's.** Every list row opens on the
  frame's inset and the `→` marker (`MODEL_MARKER`) — or that marker's width
  blank — so the marker sits under the `❯` and the names line up under the
  marker. The previewed pickers used to mark their selection with a second
  `❯`, the `/mcp` list's, which read as a second prompt; the no-text-entry
  menus (`/hooks`, `/mcp`, the startup review, `/donate`) keep the `❯`, having
  no search line for it to be confused with.
- **The detail hangs under the names** (`MODEL_DETAIL_INDENT`): the
  `(n/total)` counter, the highlighted row's description, `/model`'s
  capabilities and its failed providers' reasons. The title, the search
  line, a placeholder standing in the list's place and the hint keep the
  frame's inset. Where the terminal has room for a preview beside the list,
  `/skills` shows the selected skill's `$name` and wrapped description in
  that column, as `/login`'s lists and `/logout` do the selected provider's
  and `/settings` the values the selected setting offers over what it does
  (one builder, `model_view::StatusListPage`). The preview moves below the
  list in a narrow terminal.
- **A header names the page**: a title in the pages' title dress over one dim
  line — `/skills`' catalog count, or for the others what a choice changes and
  where it is kept (`Changes apply at once and are saved for this directory`,
  `The startup banner's art — saved for this directory`, `Keys are saved to
  ~/.alter-zero/.env for all directories`). It wraps
  rather than cuts, and each subtitle fits a 60-column terminal on one row
  unless it spells out a path, as `/login`'s do.
- **Short windows.** Five rows (`SETTINGS_MENU_MAX_ROWS`, which `/skills`,
  `/mascot` and `/spinner` share; seven for `/model`), the selection riding
  the middle, the counter under them saying where it stands. `/login`'s lists
  and `/logout` take eight (`LOGIN_MENU_MAX_ROWS`), so a provider of the
  user's own scrolls none of the seven shipped keyed ones away. `/theme` keeps
  ten (`THEME_MENU_MAX_ROWS`): its rows and counter stand no taller than the
  preview beside them, so nearly the whole catalog shows at no cost in
  height. `/settings` shows nine beside its preview for the same reason
  (`SETTINGS_BESIDE_MAX_ROWS`), its groups' headings among them, and five over
  it. The previewed pickers count too, where they used to name what the
  window hid with `↑ N more above` / `↓ N more below` rows: over a short
  window those come and go as the selection moves, and the page would jump a
  row with them. On a short terminal `/model` and `/settings` shrink their
  windows to three rows before giving up the counter and what describes the
  highlighted one.
- `/login`'s root asks its question in words — `Select login method` over
  its three ways in — and so has no search line at all: its rows are a menu's,
  numbered with the `❯` on the highlighted one, typing filters nothing and the
  cursor hides there, as on the sign-in method choice, and its ladder keeps
  the title in the search line's seat (`docs/providers/copilot.md`).

## A page that sheds rows before it flows: the compact pages

Bottom-anchoring keeps a page's *tail* on screen, which is the right thing
for a page whose choices sit at the bottom — the permission prompt's options,
the `/mcp` server page's actions. A picker is the other shape: its `❯` search line and the
highlighted row sit near the **top**, under the page's header, and its
description or preview sits below the list. Anchored on a short terminal,
such a page kept the description and the hint and flowed the search line and
the top of the list into scrollback — the row Enter would act on was
reachable only by scrolling the terminal up.

So a picker's builder takes the rows it may have and builds the **first page
that fits** them (`model_view::first_page_that_fits`), trying the most
complete first, and what yields is what the choices don't need, in codex's
order (`selection_picker_layout.rs`: *"optional gaps and previews yield
first; headers, tabs, search, and at least one result remain visible"*):

1. a long description under the list is cut to one row
   (`Description::OneRow`). A wide `/skills` preview beside the list can use
   the full height of that column before cutting its text. This keeps the
   list in view as ↑/↓ moves between descriptions of different lengths.
   `/settings` keeps the highlighted row's values, which the description goes
   before.
2. the description, a preview and the `(n/total)` counter go, and the list
   becomes a `COMPACT_LIST_ROWS` (3) window between two reserved overflow
   slots (`model_compact_list`), under the header while the header still fits
   (`model_view::compact_page_with_header`): codex's arrow rows, the `↑ N more above`
   directly under the search line and the `↓ N more below` directly over the
   hint, each blank when nothing is hidden that way, so the frame is one
   height at every selection and a blank slot is the gap the page wants
   there anyway — which is also why a slot never meets a rule: a page with
   nothing of its own between the top rule and its list (`/donate`'s lone
   address) keeps no slots, since a blank one there would be exactly the
   padding row *The frame hugs its content* forbids;
3. a header goes last: the same compact page without it, the search line
   straight under the top rule.

The height comes from two places: the reserved height and the flow pass the
terminal's, while the paint and the cursor seat pass the region already
reserved for the page — at least the chosen page's height and at most the
terminal's — and a builder that takes the first page that fits picks the
same page from either.

### Below the compact page: the search line never goes

A page that has no rung left bottom-anchors, and bottom-anchoring a picker's
compact page did to it what it had done to the whole page: on a terminal a
row or two shorter than it the search line flowed into scrollback — and the
hardware cursor, which cannot sit on a scrollback row, clamped onto a theme
or a setting at the body's top — and two rows shorter the highlighted row
went with it. So the search-line pickers (`/theme`, `/skills`, `/settings`,
`/mascot`, `/spinner`, `/model`, `/logout` and `/login`'s lists) don't stop at the
compact page. It is the first of eight rungs (`model_view::compact_page`),
each a row shorter than the last but where the overflow pair goes, which is
two rows at once — and a page with no search line shares them with its
title in the search line's seat (`/login`'s root and its sign-in method
choice, `/usage`, `/context`, the `/secrets` list):

| rows | what the page keeps |
| ---- | ------------------- |
| 9 | rule, search, `↑`, three rows, `↓`, hint, rule — the compact page, hugging both rules like every page |
| 7 | the `↑`/`↓` pair goes — codex reserves its arrow rows only beside three rows of results |
| 6 | the top rule goes: a page this short fills the terminal, so nothing on screen is above it to set apart, and the search line opens the screen |
| 5, 4 | the rows go, three to two to one — the highlighted one |
| 3 | the bottom rule goes |
| 2 | the hint goes |
| 1 | the highlighted row goes, leaving the search line |

So on any terminal at least a row tall the page fits, nothing of it flows,
and the caret sits on the search line after the query — found in the built
page (`view_prompt_row`), never pinned to row 1, since the rungs move it
up. A page with nothing to choose from —
a search matching nothing, a list still loading, an empty catalog — puts
its placeholder in the list's place (`placeholder_window`: whole while the
page keeps three rows, its first rows after) and sheds the same way, so what
was typed stays on screen above the placeholder; a page with nothing under
its list closes on the placeholder, leaving off the
blank `↓` slot that would hug its bottom rule.

The compact pages so far: `/theme` (`docs/rendering/theme.md`), `/skills`
(`docs/extensions/skills.md`), `/settings` (`docs/config/settings.md`), `/mascot`
(`docs/screen/mascot.md`), `/spinner` (`docs/screen/spinner.md`), `/model` and `/login`'s
lists (`docs/llm/llm.md`), `/logout` (`docs/providers/logout.md`),
the `/secrets` list (`docs/slash-commands/secrets.md`), and
`/donate`, whose list is of boxes rather than rows, so it collapses before
it windows — an accordion first, the addresses the highlight is not on
folded to their label rows while the highlighted one keeps its box, then
the highlighted address alone, its numbered label saying where it stands
(`docs/slash-commands/donate.md`), and `/context`, which sheds its detail's tail, its
usage rows down to the last request, then its bar and subtitle — the title
folding into one row with the window's fill — and the usage row before its
legend, which then windows around the highlight on the compact pages'
ladder with that title row as its anchor (`docs/context/context-usage.md`), and
`/usage`, which drops its link, then folds every subscription but the
highlighted one to its fullest limit — `/donate`'s accordion — then folds
its title and subtitle into one row with how fresh the numbers are, and
ends on the compact pages' ladder, one folded row per subscription windowed
around the highlight under that title row (`docs/slash-commands/usage.md`), and `/effort`,
a slider rather than a list: its axis words, its `default` tag row and its
subtitle go first, then its title and the gaps, then its rules, its labels
and its hint, down to the track alone — the one thing its keys move, kept on
every page (`docs/slash-commands/effort.md`). The `AskUserQuestion` modal walks the same kind of
ladder (`docs/tools/ask.md`): its options' descriptions yield, then its rows
window around the selection, and its chip strip of question tabs goes last,
codex's tabs-stay-longest order. `smoke.sh` Phase 139 opens them on a
12-row terminal, and the search-line pickers on 7 rows too. The `/worktree`
page (`docs/sessions/worktree.md`) sheds as well, tested in
`ui::tests::worktree_view` rather than that phase: its list of checkouts drops
the highlighted one's details, then windows round the highlight down to the
compact pages' ladder, and a checkout's actions drop their description, then
their facts. The `/warnings` page (`docs/screen/warnings.md`) drops the
highlighted warning's detail, then its subtitle, then windows its list, tested
in `ui::tests::warnings_view`. The ↓ manager's list (`docs/tools/background.md`) sheds the same
way, and the page of its finished shells with it: a last row that counts none
of those, then the highlighted shell's detail. Both are tested in
`ui::tests::background_view`. The list's runtimes tick, so a row of it left in
scrollback would go stale or cost a rebuild a second.

## Scope — which views flow

- **Flow + bottom anchor**: every content-driven framed view — the browsing
  menus (`/mcp`, `/hooks`, the startup review, `/donate`, `/export`, `/archive`, the `/goal` replacement confirmation, `/effort`, `/context`, `/usage`, `/secrets`, `/plugins`, `/warnings`, `/worktree`) *and* the windowed pickers (`/model`,
  `/login`, `/logout`, `/settings`, `/skills`), all of them line builders now
  (`*_view_lines` / `key_onboarding_lines`, their heights the built line
  count). Their content is **static per state**: it changes only on a user
  keystroke, so the frozen rows in scrollback can never go stale between
  signature checks. Eligibility mirrors `render_live_with_preview`'s
  precedence: a view flows only while it is the one actually painted (an ask
  or permission modal covers everything below it). `/context` is the one
  page here whose rows also move between keystrokes — it re-counts as the
  conversation does — but only on an event, never per frame, so it signs on
  its rows like the rest; its ladder ends on its title row alone, so like
  the search-line pickers it never actually flows (`docs/context/context-usage.md`).
  `/usage` is the same: its rows move with its reads and its countdowns, on
  an event or a slow clock frame, and its ladder ends on its title row alone
  (`docs/slash-commands/usage.md`). `/plugins` is both kinds at once: its list is a
  search-line picker whose ladder ends on the search line (its tab strip
  outlasting its title), so the list never flows, while a plugin's page
  bottom-anchors and flows like an `/mcp` server's; its job line
  ticks once a second, but on the page's last rows, which the anchor keeps
  on screen, so the flowed top still signs on its rows (`docs/extensions/plugins.md`).
  The open-elsewhere notice (`docs/sessions/session-lock.md`) is eligible
  too, and never actually flows either. It opens on a `--continue` boot's
  first frame, where a flow's purge would wipe the terminal's own
  scrollback, so its ladder ends on its title `…`-cut to one row.
  The choice to resume a saved goal can open on that same first frame
  and follows the same rule (`docs/slash-commands/goal.md`).

  The search-line pickers stay eligible but never actually flow: their `❯`
  search line sits in the page **top**, where a flow would take it into
  scrollback, so their builders shed rows down to the search line instead
  (*Below the compact page* above) and every page fits the terminal. They
  stay eligible so that a builder that ever overshot would still flow its
  top rather than drop it into no buffer; the hardware cursor would then
  clamp at the body top (`anchored_view_row`, the seat's skip subtraction),
  as it still does for the `/login` key step, whose field sits at the foot
  of its page where the anchor keeps it. Two of them tick between
  keystrokes — the `/spinner` picker's rows and sample, and the `/mascot`
  picker's preview, whose mascot blinks (`docs/screen/mascot-animation.md`) — so
  those two sign the selection and the query (`FlowSign::Frozen`) rather
  than their rows: were either ever to flow, a frame would not churn a
  purge rebuild.
- **Flow + bottom anchor, with a context rule**: the tool-permission prompt
  (`docs/tools/permissions.md`). Its body — the numbered write/diff, the command —
  shows **whole** now (the retired cap hid the middle behind a `… +N lines`
  tail; the tail survives only past the `PERMISSION_BODY_MAX_ROWS` safety
  ceiling, since the page is rebuilt and highlighted every draw tick). The
  tail block — question, options, hints — closes the page, so the anchor
  keeps it on screen; ↑/↓ restyle rows inside the painted tail, so the
  flowed top holds its signature. The **context cells** above the frame ride
  the flow like everything else, on one condition — they must be *static*
  (`context_is_stable`): a queued `⎿ Waiting…` cell is, since the approve
  seam runs before its `ToolStart` and nothing can change while the answer
  is pending, so it flows into scrollback whole and uncollapsed (there is no
  screenful left to compete for, so a `… +N more waiting` summary would hide
  siblings for nothing). A **live agent group** or a **running call** is not
  — the tree's bullet blinks at the frame pulse and its counters advance,
  a running call's streamed output grows its peek — and a flowed row is
  frozen in scrollback, so ticking content would go stale there or re-sign
  the flow into a purge rebuild per tick; that context gives way and only
  the static frame flows. Dropping the static cell instead was the reported
  regression: it left the prompt a box out of nowhere, with the cell in no
  buffer at all. The builder stays a fixpoint at the height the region
  actually gets — building the flowed context without the budget is what
  keeps the page independent of `term_height` there — so
  `permission_height` and `render_permission` can never disagree.
- **Flow (frozen) + bottom anchor**: the ↓ background manager's **details**
  page (`docs/tools/background.md`). Anchoring alone was the reported bug: on a terminal
  a couple of rows shorter than the page, the top rule, the `Shell
  details` title and the state under it were skipped into **no buffer
  at all**, so scrolling the terminal up ran the conversation straight into a
  headless box. They flow now like every other page — the difference is only
  what the flow is signed on. While its shell runs the page ticks, so it signs
  the shell's id and the flowed rows freeze (above). A runtime that flowed reads
  the value it had when the page was committed until something re-signs the
  flow — stale, where it used to be *nowhere* — while the page still on
  screen keeps tailing. Its output box gives up rows first, from ten down to
  three, so a one-line command's page fits a 14-row terminal whole: 12 rows
  flow the top rule and the title, 10 the whole header. The band's **list**
  page sheds rows instead (above) and never flows, and a details view whose
  shell has gone renders that list (`background_view_lines`' defensive
  fallback).
- **Flow (frozen) + bottom anchor**: the **streaming strip** itself
  (`docs/architecture/strip-flow.md`) — the running tool cell, the `● Thinking…` block, the
  live agent tree, the spinner status line, the queued messages, the toast. It
  is the region's only elastic content, so `preview_budget` used to *throw
  away* the rows it could not afford: on a 13-row terminal a running `bash`
  call lost its `+N lines` footer and its ctrl+b hint, on a 9-row one its whole
  output block, on a 4-row one the status line. `ui::live::strip_lines` builds
  it as one page now and `render_strip` paints it through
  `render_framed_tail`, so the strip keeps its newest rows and its head flows.
  Frozen, and for the same reason as the band's: the strip moves at the turn's
  own 32 ms cadence, so it signs `ui::live::strip_flow_key` — what the strip is
  *of* — rather than its rows. A streaming reply's **frontier** is excluded:
  `StreamRender` commits its completed lines already, so nothing it drops is
  lost, and flowing it would re-sign per chunk. Only while the composer is on
  screen — a composer-replacing view splits the region with `view_split`, and
  there that view's page is the one that flows.
- **Flow + bottom anchor, per page**: the `AskUserQuestion` modal
  (`docs/tools/ask.md`). Its builder is a line builder like the rest — one flat
  row list per *page* (a question tab, the Submit review), the side-by-side
  preview panel just spans within those rows — and nothing in it ticks: the
  chips, options and entry fields change only on a keystroke. So each page
  flows exactly like a picker: the tail block (options, hints, closing
  rule) closes the page and stays painted, the skipped top (the chip
  strip, the question, the first options) flows, a tab move or an answer
  re-signs the flow into the purge rebuild (the search-line rule), and a
  tail-only ↑/↓ holds it. The retired top-drop clamp instead cut those top
  rows into *no* buffer — on a small terminal the modal opened mid-option
  with its question unreachable, the reported "it hides the texts".

## Why not…

- **…an internal scroll (a pager inside the frame)?** It would trap the
  content behind a new key grammar (↑/↓ already move selections in these
  menus) and behind a window the terminal's own scrolling can't reach. The
  codebase's precedent is the opposite: the permission prompt deliberately
  scrolls displaced chat into *real* scrollback so the user "can scroll the
  terminal up and re-read anything while it asks".
- **…making the region itself taller than the screen?** `term::InlineViewport`
  paints the region as a screen rect; rows above the screen top are by
  definition scrollback, which is what the flow commits. Reusing the rebuild
  path means no new viewport machinery — `write_above` already seats the
  region below an arbitrarily long tail.
- **…letting the ↓ manager's details page sign its rows like the rest?** It
  does once its shell has finished. Before that it ticks once a second, and
  again for each piece of output, so every one of those frames would re-sign
  the flow and answer with a purge rebuild — the whole screen wiped and rewritten,
  which loses the user's scroll position and flickers. Freezing the flowed
  top is the trade: those rows go stale rather than missing.
- **…keeping the ↓ manager's output box at ten rows on every terminal?** It
  used to stand there, and the page flowed from 23 rows down. That spent a
  short terminal on older output and pushed off it the rows that say which
  shell this is and how long it has run. The box is now as tall as what the
  shell printed, too, so while the page flowed each of a server's first lines
  would have changed its height and rebuilt the screen. Giving up the box's
  rows before the page flows, and holding it at three once it does, keeps the
  header on screen and the flow still.
- **…the permission prompt's cap-and-pad (`… +N lines`)?** It keeps the
  options on screen but hides the middle of the content — the exact complaint
  here. It stays right for the *prompt*, whose context rows tick (a live agent
  tree) and whose answer shouldn't wait on a scroll; a browsing page's content
  is the point of the page.

## The invariants it leans on

- Invariant 3 (content-anchored viewport, rebuilds via `term::reflow`): the
  flow rides the same purge rebuild every resize and history rewind uses;
  `write_above` scrolling a long tail into the empty scrollback is exactly the
  seat the flow needs.
- Invariant 4 (`commits_allowed` gating): pausing commits under a flowed view
  is the agent-session-view rule applied to a second screen-covering view.
- The signature check runs in the draw tick before painting, so a flow is
  established/refreshed/cleared atomically with the frame that shows it.
