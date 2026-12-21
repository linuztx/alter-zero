# TUI design guide

`CLAUDE.md` loads this guide beside `AGENTS.md` in every coding session.
Read it before changing `src/ui/`, a page's keys in `src/app/`, or what
`src/tui/` paints. Where the code differs, follow the guide (*Known drift*).

## Build from the sibling

Nothing on screen is designed twice; that is why the app looks like one
thing. Before you build a page, a cell or a band:

1. **Find its family and closest sibling** in *Every page* (cells and bands:
   *The transcript*, *The live region*).
2. **Read the sibling** — builder, tests, `theme.rs` section, doc page — and
   build from the same helpers and consts. The page kit is
   `src/ui/model_view.rs` (named for the first picker; every page uses it),
   with `ui::header::page_title_line`, `view_flow::render_framed_tail` and
   `layout::view_height`.
3. **Wire it where the sibling is wired**: grep the sibling's `App` field and
   type (`archive_confirm`, `ArchiveConfirm`) across `src/` and `tests/` and
   add your arm beside each hit — the key router, the region's paint, the
   flow, the cursor, the Ctrl+B hint, the viewport's height, the paste
   router, the `ui` re-exports, `tests/api_surface.rs` — in the same order,
   then follow the sibling's `Action`s to their `Session::on_action` arms.
4. **Say whose it is.** The module header and its `theme.rs` section name the
   sibling and what it lends (`archive_view`: *"The `/export` page's frame"*).
5. **Reuse; never fork.** Widen a helper or give it a parameter; never copy a
   builder to change three lines (*The kit*). Where a page says what a
   sibling says, alias its const so one edit moves both, as `MASCOT_HINT`
   aliases `THEME_HINT`. A family's look changes in every member or in none.
6. **New vocabulary is a decision.** A glyph, colour role, size, key or hint
   wording no sibling has gets its reason in the feature's doc page and its
   rule here, in the same commit. Where codex or Claude Code has the same
   thing, match its words and look unless a rule here says otherwise.

## The screen

Inline: finished content is committed to the terminal's own scrollback and
never repainted; only the live region at the bottom is redrawn.

```
  …scrollback: the banner, then every committed cell
● Reading 2 files…                                 ┐ the strip, only while
  ⎿  src/ui/theme.rs                               │ something is live: running
                                                   │ cells, ● Thinking…, a reply's
⣤⣀⣀⣀ Hatching… (3s · ↓ 1.2k tokens · esc to interrupt) last line; the status line
  ⎿  Tip: …                                        │ and what hangs off it;
                                                   │ queued messages; the toast,
❯ a message queued for after this turn             │ straight above the box
  Copied last message to clipboard                 ┘
─────────────────────────────── fix the wrap bug ─  the composer; its top rule
❯ type here                                         carries the thread's title
──────────────────────────────────────────────────
  ◆ gpt-5.5 high · 1 shell  ▰▱▱▱▱▱▱▱ 18k/300k (6%)  the footer: what the session
  ▸ ~/src/alter-zero ⎇ main                ⏵⏵ auto  talks to and where; or one band
```

- A page replaces the box and nothing else: the strip keeps its rows above
  it, squeezed first (`layout::view_split`), so a page opened mid-turn hides
  nothing of the turn.
- At most one band sits below the box — the `/` palette (including goal
  controls), `@` files, `$` skills, `?` shortcuts — and displaces the footer.
  The Ctrl+R search line, the Esc-Esc hint, the `!` shell hint, the roster's
  hints and the goal editor's hint take the footer's model row, its workspace
  row staying under them. What sits below
  the box is reserved below it, so the box and caret never move.
- A modal (the permission prompt, the ask modal) replaces the whole region,
  never the cells that raised it. The pagers — Ctrl+O, Ctrl+D, `/resume`,
  `/diff` — take the alternate screen.
- A new strip element or band joins exactly one shared sum (`ui::hang_rows`,
  `ui::menu_rows`, `live::strip_lines`), counted by the builder that paints
  it, so reserved and painted rows agree; the box keeps `LIVE_MIN_HEIGHT` and
  the preview gives way first (`docs/architecture/strip-flow.md`).

## Tokens

Every glyph, string and size a renderer draws is a `const` in
`src/ui/theme.rs`, in the section of the feature that owns it; every colour
is an accessor there over the active theme's `Palette` (`src/ui/palette.rs`).
No glyph, word, size or `Color` literal at a call site: a new colour is a new
role filled in **every** theme table, plus its accessor
(`docs/rendering/theme.md`).

### Colour

Reach for the role, then for the accessor a sibling already uses.

| role | what wears it |
| --- | --- |
| `text` | the reply, typed text, a tool's output, the slider's knob (`ai_color()`) |
| `text_muted` | a list row not selected, a settings value, the footer gauge's resting fill (`model_id_color()`) |
| `dim` | everything secondary: subtitles, descriptions, counters, hints, placeholders, the `⎿` corner, a toast, a waiting or running bullet, a settled summary, a reply's table borders and quote bar, the folders above the cwd and the branch (`tool_dim_color()`; `model_meta_color()` and `menu_dim_color()` over it) |
| `border` | every rule (`border_color()`) |
| `user_fg` / `user_bg` | the user's message on its muted bubble |
| `selection_bg` | `/resume`'s selected row |
| `accent` | what is selected or acted on: a selection, a hint's key, the system `●`, the footer's `◆` and model, inline code (`menu_selected_color()`); the title gradient's near end |
| `on_accent` | ink on an `accent` chip: the ↓-focused footer chip, the composer rule's label, Ctrl+D's role chip |
| `link` | a link, a list marker, the cwd's name and its `▸`; the title gradient's far end |
| `success` | done or accepted: a finished tool's `●`, `✔`/`✓`, a diff's `+` (`tool_ok_color()`) |
| `error` | someone said no or something broke: a failed tool, a rejection, a diff's `-`, shell mode, a page's error (`error_color()`) |
| `warning` | attention while nothing has failed: waiting for input, retrying or offline, a gauge past its first threshold, an unanswered question (`status_retry_color()`) |
| `purple` | reasoning: `Thinking for`, the thinking and speed modes (`status_thinking_color()`) |
| `diff_add_bg` / `diff_del_bg` | an added or removed row's ground |
| `diff_add_mark_bg` / `diff_del_mark_bg` | the characters that actually changed |
| `pulse_dim` | the low point of the `pulse` spinner's breath |
| `shine` | light on the banner mascot: a sweep, a glint, a glow, a spark or mark beside it (`mascot_shine_color()`) |
| `code` | the syntax theme of code blocks and file cells |

- **A status is a fact, not an alert.** Colour only the mark the eye hunts
  for (`✔` green; its word and `◯` dim). A gauge or bar turns amber, then red
  (`USAGE_WARN_PERCENT`, `USAGE_FULL_PERCENT`).
- **Only a resolution lands as colour, and only on the bullet.** A running
  bullet is dim and blinks, in the strip alone, at one width
  (`docs/rendering/tool-pulse.md`); a message's text keeps its ink whatever
  its bullet says. A toast's failure is the softened `toast_error_color()`,
  a page's is `error_color()`.
- **Secondary text is the `dim` role.** `Modifier::DIM` appears once, on a
  removed diff row's text (`ui::file_cell`).
- **Modifiers**: bold for a title, a bullet, the selected row's label, the
  characters a filter matched, the task in progress, the working
  directory's name, markdown's strong;
  italic for a thought, a reply's quote and markdown's emphasis, which
  stands upright in italic text so it still shows; underline for exactly a
  link's clickable run; reverse for the Ctrl+R match
  (`SEARCH_HIGHLIGHT`); strike for a completed task.
- **A page title wears the title dress**: bold, washed `accent` → `link`
  across its width (`ui::header::page_title_line`), as the status verb does.
  A modal's title is bold accent; nothing else is a flat accent title.

### Glyphs

Each glyph means one thing everywhere; reuse its const, never retype it.

| glyph | means | consts |
| --- | --- | --- |
| `❯` | where you are: the composer's prompt and a user's message, a search line, the highlighted row of a page with no search line; one per page | `PROMPT`, `USER_BULLET`, `MODEL_PROMPT`, `HOOKS_MARKER`, `PERMISSION_MARKER` |
| `→` | the highlighted row under a `❯` search line, and in a band | `MODEL_MARKER`, `MENU_MARKER` |
| `●` | a cell's bullet, coloured by what it is: reply, system, error, tool state | `AI_BULLET`, `SYSTEM_BULLET`, `ERROR_BULLET`, `TOOL_BULLET` |
| `⎿` | a result or detail hung under a header or the status line | `TOOL_RESULT_PREFIX`, `TIP_LABEL` |
| `…` | cut, or still under way (`Running…`); one character, never `...` | `TOOL_HEADER_ELLIPSIS`, `TOOL_MORE_PREFIX` |
| `·` | between facts on one row, spaced | `FOOTER_SEPARATOR` |
| `◆` | the model follows, leading the footer's model row: `◆ gpt-5.5` | `FOOTER_MODEL_MARK` |
| `▸` | the working directory follows, leading the footer's workspace row: `▸ ~/repo` | `FOOTER_CWD_MARK` |
| `⎇` | a git branch follows: `~/repo ⎇ main` | `FOOTER_BRANCH_SEPARATOR`, `RESUME_BRANCH_GLYPH` |
| `⏵⏵` | a permission mode follows: `⏵⏵ auto` | `FOOTER_MODE_MARK` |
| `—` | before a consequence or next step, spaced: `Checkpoints off — {reason}` | |
| `✓` | the active model, the current level | `MODEL_ACTIVE_MARK` |
| `✔` `◯` | on and off, configured and not; `✔` done | `LOGIN_CONFIGURED_MARK`, `LOGIN_UNCONFIGURED_MARK` |
| `⚠` | caution: `⚠ not trusted` | `HOOKS_UNTRUSTED_BADGE` |
| `↑` `↓` | rows a window hides (`↑ 3 more above`); in the status line, tokens in and out | `HOOKS_UP_MARKER`, `HOOKS_DOWN_MARKER` |
| `≈` | an estimate, not a count the provider gave | `SUMMARY_ESTIMATE_MARK` |
| `!` | shell | `SHELL_BULLET` |
| `─` `╌` `╭` | a frame's rule; the permission body's dashed rule; a rounded box | `VIEW_RULE`, `PERMISSION_BODY_RULE`, `DEVICE_BOX_TOP_LEFT` |
| `▎` | a quote in a reply: a bar down its left edge, one per level, on every row it takes | `QUOTE_BAR` |
| `♥` | a support or community page's title | `DONATE_HEART` |

A feature's own set stays its own: the tasks' `◻ ◼ ✔` and `› blocked by`,
the ask chips' `☐ ☒`, the effort track's `●━◉─○`, `/resume`'s `›`, the agent
tree's `├ └ │`, the theme swatches' `●`, the footer gauge's `▰ ▱`.

### Geometry

- **Two columns** is the left inset of everything — rows, titles, hints, the
  footer, a toast (`INDENT`, `MODEL_INDENT`, `MENU_INDENT`, `FOOTER_INDENT`).
  A list's detail hangs under its names at `MODEL_DETAIL_INDENT`; the modals
  inset one column (`PERMISSION_INDENT`).
- **Windows are short and centred** on the selection
  (`menu::centered_window`): five rows (`SETTINGS_MENU_MAX_ROWS`,
  `HOOKS_MENU_MAX_ROWS`, `MENU_MAX_COMMANDS`, `FILE_MENU_MAX_ROWS`), seven
  for `/model` (`MODEL_MENU_MAX_ROWS`), ten for `/theme`
  (`THEME_MENU_MAX_ROWS`), three on a compact page (`COMPACT_LIST_ROWS`).
- **Columns hold still**: a column is sized from every row it could show,
  never the visible window or one row's text (the `/settings` value column,
  `/usage`'s one bar length). The `/model` tag is the exception so a long
  off-screen id cannot force a wide gap. Every frame of a spinner, mascot
  or ripple is one width.
- **Width is display columns** (`wrap::cols`), never `chars().count()`, and
  every painted cell goes through `term::visible_cells`
  (`docs/rendering/table-streaming.md`).
- **Text a user must read whole wraps** (`model_view::model_wrapped_rows`,
  titles and subtitles too); a one-row element is cut with a `…`
  (`wrap::ellipsize`, `wrap::clamp_spans`; a path from its middle, keeping
  its root and name, `wrap::ellipsize_path`, or from its start in a column,
  `wrap::ellipsize_start`; a branch from its middle, `wrap::ellipsize_middle`),
  never silently (`truncate_cols`), the `…` against
  its word. A row too narrow gives up whole clauses in a fixed order.
- Assistant markdown wraps with `wrap::wrap_text` (prefix-stable, AGENTS.md
  invariant 2); what a user or a command typed keeps its spaces
  (`wrap::wrap_output`); a field sizes through `layout::text_field_width`.

## Pages

A composer-replacing page — picker, menu, confirmation, form, read-only
page — is drawn in the composer's place.

```
──────────────────────────────────────────────
  Settings                                     title, in the title dress
  Changes take effect at once and persist …    what a choice changes, dim
                                               one blank row between blocks
  ❯                                            the search line, if it filters

  → Hide thinking        false                 the window: `→` under the `❯`
    Verbose output       false
    (1/25)                                     the counter, under the names

    Hide the model's chain-of-thought …        the highlighted row's detail

  Type to search · Enter/Space to change …     the hint, always last
──────────────────────────────────────────────
```

- **One line builder; its length is the height.** `<name>_view_lines`
  builds the page rule to rule, `layout::view_height` reserves its `len()`,
  `view_flow::render_framed_tail` paints it bottom-anchored, and a
  `flow_page` arm signs its flow. `archive_view` is the shortest whole
  example.
- **The frame hugs its content** (`docs/architecture/view-flow.md`):
  `model_view::model_rule` above and below, blocks joined by exactly one
  blank row — none against a rule, none stacked.
- **A header names the page**: a picker's title over one dim line saying what
  a choice changes and how far it reaches (`model_view::picker_header`); the
  boxed and menu pages' title over a blurb one blank row down. Both wrap,
  never cut.
- **The selection is one colour**: marker, number and label in
  `model_selected_color()`, the label bold (`model_view::marked_row_head`);
  other rows a marker-wide blank and `model_id_color()`; numbers,
  descriptions and meta `model_meta_color()`.
- **Detail goes under the list**: the `(n/total)` counter
  (`model_view::list_counter_line`) and the highlighted row's description,
  never a description per row. Where the width allows, a preview drawn by the
  real renderer sits beside the list instead (`model_view::PreviewLayout`).
- **Nothing to choose** is a dim placeholder in the list's place
  (`THEME_NO_MATCH`, `MODEL_LOADING`, `model_view::placeholder_window`).
  Never open an empty page: a command with nothing to show raises an info
  toast and opens nothing (`Nothing to export`).
- **No text entry, no cursor**: the hardware cursor hides and its seat
  follows the highlighted row (`ui::cursor_visible`). A field brings the
  caret back, seated on the row found in the built page
  (`model_view::view_prompt_row`), never a constant.

### The kit

Reach for these before writing a builder.

| need | helper |
| --- | --- |
| a picker's frame; a header | `model_view::picker_page`; `model_view::picker_header`, or the title alone, `ui::header::page_title_line` |
| search line, window, counter | `model_view::search_line`, `model_view::list_window`, `model_view::list_counter_line` |
| a row's marker and name; its detail | `model_view::marked_row_head`; `model_view::model_description_rows`, `model_view::model_wrapped_rows` |
| a placeholder; a terse hint | `model_view::model_placeholder_row`; `model_view::terse_hint_row` |
| a rule; blocks between rules | `model_view::model_rule`; `model_view::framed_page` |
| shedding | `model_view::first_page_that_fits`, `model_view::compact_page_with_header`, `model_view::model_overflow_slot` |
| a preview beside the list | `model_view::PreviewLayout`, `model_view::caption_lines` |
| a window with no search line | `menu::centered_window` |
| numbered rows over boxed values | `donate_view::boxed_list_page`, `donate_view::value_box` |
| a two-answer confirmation | `archive_view::confirmation_lines` |
| painting a framed page, its flow | `view_flow::render_framed_tail`, `view_flow::view_body_skip` |
| the cursor's seat | `model_view::view_prompt_row`, `layout::menu_marker_seat`, `layout::glyph_seat` |
| an overlay's title and rules | `transcript::overlay_header`, `transcript::labeled_separator` |
| a notice card | `header::notice_card_lines` |
| cuts and colour steps | `wrap::ellipsize`, `wrap::ellipsize_start`, `wrap::ellipsize_middle`, `wrap::ellipsize_path`, `wrap::clamp_spans`, `wrap::lerp_color`, `wrap::blend_color` |

### The families

- **Search-line pickers** — `/model`, `/settings`, `/skills`, `/login`'s
  lists, `/logout`, `/plugins`' list, and the previewed `/theme`, `/mascot`, `/spinner`:
  `model_view::picker_page` over `picker_header`, the `❯` search line
  (`model_view::search_line`), the window, counter, detail and hint. Typing
  filters. `/model` aligns dim hyphenated provider tags four spaces past
  the longest visible id. It reserves the active check and narrows the gap
  to one space before cutting long ids in the middle. It keeps the name and
  whole capability facts as the window shrinks to three. Like `/skills`, its search
  field suggests what to type and scrolls with the caret.
  `/settings` and `/skills` match a row's description too.
  **Terminal title** follows **Thread title** in `/settings`. It cycles
  through `thread + project`, `thread only` and `off` without changing
  the label on the composer. Hosts without a title writer show
  `off (unavailable)` (`docs/screen/terminal-title.md`).
- **Menus** — `/hooks`, `/mcp`, the startup review, `/export`, `/secrets`,
  `/worktree`, the ↓ manager, `/login`'s questions: no search line, the `❯`
  on the highlighted row, short answer lists numbered (`1. Yes`).
  `/mcp` follows the selected server by name. Removing or replacing it
  clears any sign-in form and returns to the list. Server reviews name
  the source. Personal changes start unchecked. Space selects, Enter
  enables immediately. With no selection, only `Disable all` responds
  to Enter. Disabling applies to this directory.
- **Boxed pages** — `/donate`, `/sponsor`, `/discord`: a `♥` and the title, a
  dim blurb, numbered rows each over its value in a rounded box, the
  highlighted box in the accent, a caution only where a mistake can't be
  undone; copying keeps the page open, with a toast.
- **Info pages** — `/context`, `/usage`: read-only, usable mid-turn;
  freshness reads `updated 3m ago` or `refreshing…`.
- **Confirmations** — `/archive`, `/logout`, `/goal`'s replacement and resume pages and
  `/worktree`'s removal ask the question in the title. A dim line below
  states the change or objective. The safe answer comes first and starts
  highlighted, so pressing Enter right away changes nothing. A paused goal
  offers `Leave paused`. A stalled or usage-limited goal names the reason
  beside the objective and offers `Leave stopped`.
- **Forms** — `/login`'s key and server pages, `/secrets`' form, `/mcp`'s
  client form: a field per row, introduced by what it asks for; a secret is
  masked in the builder, never at paint time; a failure stays on the page.
  When Meta Muse receives a redirect or a web page during device sign-in,
  the error names the host to check and keeps the response body private.
- **A question is not a list**: two or three rows asking *how*
  (`Select login method`) get a title, no filter, a hidden cursor.
- **Modals** — the permission prompt, the ask modal: one builder for rows
  and the cursor's seat; the two queue behind each other.
- **Pagers** — Ctrl+O, Ctrl+D, `/resume`, `/diff`: a spaced-capitals title
  (`T R A N S C R I P T`) or the page's title, a body that scrolls (Ctrl+O and
  Ctrl+D fill past its end with `~`, `TOOL_VIEW_FILL`), hint rows at the foot.

### Short terminals and long pages

- A page taller than its region shows its tail, bottom-anchored, and its
  hidden top **flows** into scrollback (`ui::view_flow`), signed on its rows,
  or on what it is of if it ticks between keys (`FlowSign::Frozen`). While a
  page flows, commits wait (AGENTS.md invariant 4).
- A page **sheds rows before it would flow** where its family does
  (`model_view::first_page_that_fits`): the pickers, the boxed and info
  pages, `/secrets`, `/worktree`, the startup review and the open-elsewhere
  notice. A picker's descriptions go to one row, then description, preview
  and counter go and the list becomes `COMPACT_LIST_ROWS` between `↑`/`↓`
  overflow slots (`model_view::compact_page_with_header`), then the header,
  then the `compact_page` ladder (`COMPACT_RUNGS`) down to the search line
  alone — or, on a page with no search line, its title in that seat.
  `/hooks`, `/mcp`, `/export`, `/archive`, goal replacement and the ↓ manager
  flow without shedding.
- A page that opens on the first frame (the startup review, the
  open-elsewhere notice, the goal resume prompt) never flows — a purge
  rebuild then would wipe the terminal's own scrollback — so it sheds.

### Hints

The hint is a page's last block, on one row: a hint too wide drops whole
clauses, least needed first, and keeps the key that closes
(`EFFORT_HINT_SHORT`); one whose every clause must stay breaks between
clauses (`REVIEW_HINT_SEPARATOR`). Five dialects ship; write your sibling's.

| dialect | shape | where |
| --- | --- | --- |
| spoken | dim `{Key} to {verb}` joined by ` · ` with `Enter`, `Esc`, `Tab` capitalised, `↑/↓` | `/model`, `/settings`, `/theme`, `/mascot`, `/spinner`, `/effort`, `/hooks`, `/mcp`, the goal editor, the startup review, the ↓ manager, `/login`'s forms, `/plugins`' pages |
| terse | dim `{key} {verb}` joined by two spaces; lower-case, `↑↓` | `/login`'s lists and wait pages, `/logout`, the boxed pages, `/secrets`, `/export`, `/archive`, the goal confirmations, `/worktree`, `/context`, `/usage` |
| keyed | each key in the accent beside its dim label, joined by ` · ` | the modals (`Esc to cancel · Tab to amend`), `/resume`, `/diff`, the open-elsewhere notice, the `?` band, the banner |
| pager | lower-case `{key} to {verb}` three spaces apart | Ctrl+O, Ctrl+D (`TOOL_VIEW_HINT_KEYS`) |
| in-cell | parenthesised, lower-case, after what it acts on | `(ctrl+o to expand)`, `(↓ to manage)`, the status line's `esc to interrupt` |

A page keeps one dialect on every screen. A hint names keys in the order a
user reaches for them — move, act, leave — and says what each does *now*
(`esc to edit prev` while Esc would backtrack), from the predicate the key
arm uses. It never names a key the page doesn't take. A terse hint is placed
with `model_view::terse_hint_row`.

### Keys

A page owns **every** key while it is open — routed near the top of
`App::on_key()` in precedence order — so nothing reaches the composer behind
it.

- Opening a page closes the bands (`shortcuts_open`, `command_menu`,
  `file_search`, `skill_picker`) and any primed backtrack.
- ↑/↓ move and wrap at the ends of a list; Home/End jump; a slider stops at
  its ends.
- Enter acts on the highlighted row; Space toggles a switch (on a page of
  switches Enter does too); a digit on a numbered list picks its row.
- Typing filters a search-line picker, so its own actions take Ctrl (Ctrl+R
  refreshes `/model`, Ctrl+U updates a plugin); a page without one binds
  letters (`c` copy, `r` refresh, `x` stop) only to what it shows.
- Esc clears a search first, then goes back one screen, then closes; a modal
  takes it as no. The ↓ manager's details page closes on Esc and goes back
  on ← (`docs/tools/background.md`).
- Ctrl+C closes a page rather than quit; the permission prompt takes it as
  Esc. Two quit: the startup review opened at startup, and the
  open-elsewhere notice.
- Ctrl+O and Ctrl+D reach their overlays over a modal, an info page and the
  open-elsewhere notice (`App::on_key_overlay_toggle`), and the return
  repaints byte for byte. Ctrl+O, Ctrl+D and Ctrl+T keep their global
  meaning: a page passes them on or leaves them inert, never gives them its
  own.
- A paste follows the keys: a page's field takes it, and a page without one
  swallows it in its arm of `Session::on_paste`, so it never reaches the
  hidden draft.
- The page returns an `Action` for the boundary to run; it starts no work
  itself, and using it mid-turn leaves the turn running.

## The transcript

History is a sequence of **cells**, one blank row after each (a `!` command
sits flush on its output), each opening on its bullet's two columns and
wrapping under it (`INDENT`, `BULLET_WIDTH`).

- **Messages** (`ui::message_lines`): the user's words as typed on the muted
  bubble behind `❯`; the reply's markdown behind `●`, a quote in it behind
  a dim `▎` bar (`docs/rendering/markdown.md`); a system notice behind the
  accent `●`; a failure behind the red `●`; a `!` command behind the red
  `!`.
- **Goal cells** (`ui::message_lines`, `docs/slash-commands/goal.md`) use
  the system notice's accent `●` and a bold heading. `Goal set` and
  `Goal updated` hang the literal objective below it in the tool result's
  `⎿` gutter. `Goal paused`, `Goal resumed` and `Goal cleared` each take
  one line. The footer alone follows the live state. Ctrl+O pins the
  heading above a long objective and labels the model's update note
  `Goal instructions` in the usual dim style, showing the `goal_update`
  block verbatim. The opening `user_goal`
  block appears in Ctrl+D, not as a second transcript entry.
- **A tool cell** is a bold `● Name(args)` over a `⎿` result
  (`ui::tool_header_lines`). The bullet is its state: dim while it waits
  (`⎿ Waiting…`), blinking grey while it runs, then green or red. A path
  follows the path display rule (`docs/tools/tools.md`); a long header is
  cut at `TOOL_HEADER_MAX_ROWS` rows on `…`.
- **Output folds, counted in the unit Ctrl+O shows**: a settled command shows
  `TOOL_FOLD_ROWS` rows over `… +N lines (ctrl+o to expand)` — or one more
  row whole, since a hint must not cost the row it hides; a file cell peeks
  `FILE_PEEK_LINES`; a `!` command never folds. A cell never grows when it
  settles.
- **Live things settle into facts**: `● Thinking…` becomes a dim,
  bullet-less `Thought for 1m 5s · 1.5k tokens`; a group's `● Reading 2
  files…` becomes `Read 2 files (ctrl+o to expand)`; a turn ends on
  `Hatched for 12s · 11:14 PM`, the time it finished (`docs/rendering/thinking-stream.md`,
  `docs/tools/tool-groups.md`).
- **A resolution is said where it happened**: a red `⎿ User rejected write to
  hello.py`; a dim `⎿` note for an allow the user didn't give; a hook's block
  as a red cell naming the hook and its file; a background shell's or
  agent's end as a green or red `●` notice where the model read it.
- **A committed row never changes**, text or colour (AGENTS.md invariant 2);
  what still moves lives in the strip until it settles, and streaming text
  is flushed before a tool or a thought (invariant 4).
- A cell's builder is pure over `(item, width)`; a picture is reserved by
  the builder and drawn at the boundary (`docs/rendering/images.md`); a link
  is one OSC 8 run whose dress covers exactly the clickable text
  (`docs/rendering/links.md`).

## The live region

- **The status line**: the session's spinner, a verb from `STATUS_VERBS` in
  the title gradient under a shimmer, then its metrics in parentheses joined
  by ` · `, ending `esc to interrupt` (`STATUS_INTERRUPT_HINT`); amber while
  offline. Rows hang off it on `⎿` — the offline ripple, the compaction row,
  the task checklist, a tip after `TIP_DELAY` — in one slot sized by
  `ui::hang_rows` (`docs/screen/status-indicator.md`).
- **A toast** (`App::toast`) is one row straight above the box, dim, or
  softened red for a failure, cleared by time. It confirms or refuses; it
  never asks, never enters `history`, and nothing is refused silently
  (`docs/screen/toast.md`).
- **A band**: rows on `→ ` or its blank (`MENU_MARKER`, `MENU_INDENT`), the
  whole selected row in the accent, a centred window over a dim `(n/total)`
  (`ui::menu_rows`). The `?` band is a grid of accent keys over dim labels
  (`docs/input/shortcuts.md`).
- **Goal controls** share the palette band. Tab on `/goal` fills `/goal `
  and lists `clear`, `edit`, `pause`, `resume` as bare words over the dim
  counter. ↑/↓ and Ctrl+P/N wrap, Tab completes the first word under the
  caret and preserves the tail, Esc hides suggestions until the next edit.
  Enter submits the literal draft so the first suggestion can never clear a
  goal by accident. `@` and `$` mentions take priority. During an active goal
  turn the `?` grid labels both Esc and Ctrl+C `to interrupt`.
- **Edit goal** uses the multiline composer. Its label takes the title's
  place on the top rule and its hint takes the model row. Enter saves,
  Ctrl+J inserts a newline, Esc or Ctrl+C cancels.
- **The footer** is two rows, each led by its mark in the colour of the name
  it leads. The model row: `◆` and the model in the accent, its thinking and
  speed modes in purple, `· N shells`, and pinned right the context gauge — a
  bar of `▰` over `▱`, the counts, the whole percent — dim, then amber, then
  red. The workspace row: `▸` in the link blue and the cwd's name bold in
  it, its folders, ` ⎇ ` and the branch dim (the banner's cwd wears the
  same), and pinned right the permission mode, warming with its autonomy,
  behind `⏵⏵`. A mark and what is pinned are never cut: the gauge sheds
  its counts, then its bar, and the path and branch share their row
  (`docs/screen/footer.md`). A goal adds a dim status before the permission
  mode. Narrow rows shed the detail in parentheses, then the whole status.
- A clipped command in a collapsed group makes room before its `…` for
  the clock and line count or the result (`docs/tools/tool-groups.md`).
- A running tool's delayed Ctrl+B hint is dim and shares its last preview
  row when it fits. Omit the hint rather than grow the cell or cut its clock
  (`docs/tools/background.md`).
- The region is never blanked to repaint it: commits ride inside the
  synchronized frame (`docs/architecture/flicker.md`).

## Copy

- **Sentence case.** No closing period on a title, row, label, hint,
  placeholder or toast; a description or blurb of whole sentences ends on
  one. A confirmation's title is its question.
- **Titles**: `Select {thing}` for a picker (`Select theme`), a noun for a
  place (`Settings`, `Context usage`). The subtitle says what a choice
  changes and how far it reaches (`The interface's colours — applies in
  every directory`).
- **Tense follows state**: under way is the -ing form and `…` (`Running…`,
  `Loading models…`); settled is the past tense (`Ran 1 shell command`,
  `Thought for 3s`). A state that fills a row is capitalised; one trailing a
  value is lower-case (`updated 3m ago`, `refreshing…`).
- **Empty and failed**: no matches read `No matching {things}`; an empty list
  names where to add one (`No skills found. Add one at:`); a failure reads
  `Couldn't {verb}` on a page, `{Thing} failed: {reason}` in a toast and
  `Failed to {verb}: {reason}` in a committed notice, a refusal `Can't
  {verb}: {why}`. Name the negative (`◯ unconfigured`) and the fix (`ollama
  serve`); feedback is never called an error.
- **Toasts**: a switch reads `Label: value` (`Theme: {name}`); a copy
  `Copied {what} to clipboard`; a reason follows `: `, a next step ` — `.
- **Names** in a notice are double-quoted (`Agent "…" finished · 4s`); a
  slash command keeps its slash; a key is spelled as the hints on the same
  surface spell it.
- **Numbers** are humanized by the shared formatters: tokens
  `format_token_count()` (`1.5k`), durations `format_elapsed()` (`1m 30s`),
  limits `format_timeout()` (whole: `2m`), ages `model_view::age_text`
  (`updated 3m ago`); dates read `resets in 1d 23h · Tue 2:36 PM`. A clock
  time is `CLOCK_TIME_FORMAT` (`3:58 PM`, no leading zero) over
  `app::local_datetime`; a past one is dated once it is not today
  (`Dec 18 at 11:14 PM`). A count
  agrees with its noun (`1 line`); a share is a whole percent, `>99%` and
  `<1%` meaning nearly all or none (`meter::percent_text`); the status line
  leaves out a count still at 0.
- The app names itself through `alter_zero::APP_NAME`, never a literal.
  A command it suggests (a tip, the update card) names the program as it
  was run, `App::program_name()` and `update::update_command()`, so a
  session started as `az` or Windows’ `az.exe` reads `az update` (`docs/cli/cli.md` *The
  program's name*).

## Motion and frames

- Nothing draws on its own: a state change calls `frame.schedule_frame()`,
  and what moves by the clock alone — a spinner, a blink, an age, a preview —
  books its next frame through `ui::animation_frame_in()`, so a still screen
  books none (`docs/performance/idle-cpu.md`).
- Nothing animates under an overlay or in a committed copy, and an unseeded
  `App` never animates; a new always-on animation is pinned off in
  `scripts/smoke/lib.sh`, as `ALTER_ZERO_TIPS=0` is.
- What moves at 32 ms is keyed on content, never rows (`FlowSign::Frozen`),
  and chrome reacts to *that* a key was taken, never to *which*.

## Every page

The sibling each page was built from, the hint it writes and the page that
says why. A new page adds its row in the same commit.

| module | page | family, built from | hint | doc |
| --- | --- | --- | --- | --- |
| `archive_view` | `/archive` | confirmation, `export_view` | terse | `docs/sessions/archive.md` |
| `ask_view` | ask modal | modal, `permission_view` | keyed | `docs/tools/ask.md` |
| `background_view` | ↓ manager | menu (the first) | spoken | `docs/tools/background.md` |
| `classifier_view` | Ctrl+D, Tab | pager, `context_view` | pager | `docs/tools/permissions.md` |
| `config_review_view` | startup review and changes to personal MCP servers | menu, `hooks_view`; sheds | spoken | `docs/config/config-review.md` |
| `context_usage_view` | `/context` | info, `donate_view` | terse | `docs/context/context-usage.md` |
| `context_view` | Ctrl+D | pager, Ctrl+O's | pager | `docs/context/context.md` |
| `diff_view` | `/diff` | pager, workbench | keyed | `docs/slash-commands/diff.md` |
| `discord_view` | `/discord` | boxed, `sponsor_view` | terse | `docs/slash-commands/discord.md` |
| `donate_view` | `/donate` | boxed (the first), `hooks_view` | terse | `docs/slash-commands/donate.md` |
| `effort_view` | `/effort` | slider in the picker frame | spoken | `docs/slash-commands/effort.md` |
| `export_view` | `/export` | menu, `donate_view` | terse | `docs/slash-commands/export.md` |
| `goal_view` | `/goal` | confirmations, `archive_view`, and the composer | terse, editor spoken | `docs/slash-commands/goal.md` |
| `hooks_view` | `/hooks` | menu, `background_view` | spoken | `docs/extensions/hooks-menu.md` |
| `login_view` | `/login`, `/logout` | pickers, questions, forms, waits, `archive_view` confirmation | terse, forms spoken | `docs/providers/chatgpt.md`, `docs/providers/meta.md`, `docs/providers/logout.md` |
| `mascot_view` | `/mascot` | previewed picker, `theme_view` | spoken | `docs/screen/mascot.md` |
| `mcp_view` | `/mcp` | menu, `hooks_view` | spoken | `docs/extensions/mcp.md` |
| `model_view` | `/model` | picker (the first) | spoken | `docs/llm/model-cache.md` |
| `open_elsewhere_view` | open elsewhere | notice; sheds | keyed | `docs/sessions/session-lock.md` |
| `permission_view` | permission prompt | modal (the first) | keyed | `docs/tools/permissions.md` |
| `plugins_view` | `/plugins` | picker, ask chips; pages `mcp_view` | mixed; pages spoken | `docs/extensions/plugins.md` |
| `resume_view` | `/resume` | pager picker | keyed | `docs/sessions/resume.md` |
| `secrets_view` | `/secrets` | menu and form, `donate_view` | terse | `docs/slash-commands/secrets.md` |
| `settings_view` | `/settings` | picker, `model_view` | spoken | `docs/config/settings.md` |
| `skills_view` | `/skills` | previewed picker | mixed | `docs/extensions/skills.md` |
| `spinner_view` | `/spinner` | previewed picker, `theme_view` | spoken | `docs/screen/spinner.md` |
| `sponsor_view` | `/sponsor` | boxed, `donate_view` | terse | `docs/slash-commands/sponsor.md` |
| `theme_view` | `/theme` | previewed picker (the first) | spoken | `docs/rendering/theme.md` |
| `usage_view` | `/usage` | info, `context_usage_view` | terse | `docs/slash-commands/usage.md` |
| `worktree_view` | `/worktree` | menu, confirmation, `export_view` | terse | `docs/sessions/worktree.md` |

Outside the `*_view` modules: the bands (`ui::menu`), the footer and toast
(`ui::footer`), the status line (`ui::status`), the checklist (`ui::tasks`)
and the Ctrl+O transcript (`ui::transcript`).

## Known drift (do not copy)

Code that breaks a rule above. Fix it when you touch it; never cite it.

- Hints: `/skills` and the `/plugins` list join terse words with ` · ` and
  capitalised keys; the permission prompt (`ctrl+e` after `Esc` and `Tab`)
  and the open-elsewhere notice (`r to retry` beside `r retry`) mix two
  spellings; `MCP_SERVER_HINT` reads `Esc to back`; `/diff` paints its keys
  in `ai_color()`; ↑/↓'s verb varies (`navigate`, `select`, `move`); the ↓
  manager's empty list offers keys it doesn't take (`BG_EMPTY_HINTS`).
- Respelled consts that should alias: `WORKTREE_MENU_HINT` repeats
  `EXPORT_HINT`, `WORKTREE_ACTIONS_HINT` repeats
  `LOGIN_PROVIDER_HINT`, `WORKTREE_READING_HINT` repeats `USAGE_HINT_CLOSE`.
- `/skills`, `/plugins` and `/worktree` paint page errors in
  `toast_error_color()`; the modals use `Color::Reset` for text.
- The ↓ manager and `/mcp`'s actions don't bold the selected label, and the ↓
  manager seats its cursor in the far corner.
- `/plugins`' removals open on the action, not the safe answer (as codex's
  do; `docs/extensions/plugins.md`).
- Literals that belong in `theme.rs`: words in `/worktree`, `/resume`, the
  ask modal, `/diff`, `/plugins`' confirm page, `/hooks`' field labels and
  the permission mode toasts (`src/tui/permission.rs`); box corners in
  `hooks_view` and `background_view`. Colour outside the palette:
  `wrap::legible_on` walks to `Color::Rgb` white or black, and
  `OPEN_ELSEWHERE_MARK` is a colour emoji no theme colours.
- Pastes reach the hidden draft under `/skills`, `/hooks`, the startup
  review and the ↓ manager, which have no `Session::on_paste` arm; `/resume`
  gives Ctrl+O (density) and Ctrl+T (a preview) meanings of its own.
- Silent `truncate_cols` cuts in the modals, `ui::menu` and
  `background_view`; `wrap::ellipsize` keeps a space before its `…`
  (`live::composer_rule_label` trims it); `+1 lines` and `1 tokens` are
  reachable.
- Eight copies of the frame's block-join loop wait for
  `model_view::framed_page`, four keyed-hint builders for a shared helper.
- Terse hints outside the confirmations and the `/login` and `/logout`
  lists cut on a `…` rather than drop whole clauses.
- `HOOKS_EMPTY` and the pagers' empty lines (`TOOL_VIEW_EMPTY`) end on a
  period.
- `/diff` marks its selected file with the quote's `▎` (`DIFF_SELECTED`),
  where a highlighted row takes `❯` or `→`.
- Comments that lag: `ToolStatus::Running` says blue, `BG_MARKER` calls
  itself the resume picker's `❯`, and the `/login` code says `✓` where the
  row shows `✔`.

## Keeping this page true

Update this guide in the same commit as the code. `ui::tests::tui_design`
checks each `*_view` row in *Every page*, each `Palette` role in *Colour*,
cited names and the 40 KiB limit. Keep rules here and reasons on the
feature's page.

Testing what a user sees: build on plain lines and a `Buffer`, read back
with `plain()` and `row()` (`src/ui/tests/mod.rs`); a page's states live in
`src/ui/tests/`, its keys in `src/app/tests/`. Every state of a framed page
passes `assert_frame_hugs_content()`, its title `wears_the_title_dress()`
(painted, `painted_title_wears_the_dress()`); a shedding page walks every
height from 1 up at a narrow and a wide width
(`assert_sheds_to_its_search_line()` and `assert_caret_on_search_line()` for
a picker). Colour is asserted by role under `ui::with_theme`, never by RGB.
A visible change runs its smoke phase (`scripts/smoke.sh <id>`;
`139-shortpages` for short terminals), and a new page gets one.
