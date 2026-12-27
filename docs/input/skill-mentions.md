# `$` skill mentions — a skill picker below the box

Date: 2026-08-12

## Goal

Typing **`$`** in the composer opens a **skill picker** below the input box —
openai/codex's `$` skill-mention popup, presented in this TUI's band style:
type `$`, fuzzy-filter the discovered skills as you type, ↑/↓ to choose,
**Tab/Enter inserts the mention** (`$name` — the sigil stays, plus a
separating space), Esc dismisses. The mention can sit **anywhere in the
message** (`Hello world $dataviz …chart this`), and submitting a message that
carries one makes the model **load that skill's manual** before answering,
unless the instructions are already in its context. To run a skill rather than
mention it, open the message with `/name` (`docs/input/slash-skills.md`). An MCP
server's skill is in the list as `$server:name`, tagged `[MCP]`
(`docs/extensions/mcp-skills.md`), and is asked about when the model loads it:

```text
────────────────────────────────────────────────────────────────────────
❯ $
────────────────────────────────────────────────────────────────────────
  $dataviz                 Generate or edit charts for websites, games,…
→ $skill-creator           Create or update a skill
  (2/2)
```

## What the references do (from `/tmp/codex`, `/tmp/claude-code-source-code`)

- **codex trigger** (`tui/src/bottom_pane/chat_composer/completion_target.rs`):
  the `$` must open a whitespace-delimited token with the cursor inside it —
  `foo$bar` and `US$5` never trigger. Mention names continue over
  `[A-Za-z0-9_-]` (`is_mention_name_char`) and end at the first other byte,
  so `$dataviz,` still queries `dataviz`. A bare `$` lists everything.
- **codex shell rejection** (`dollar_query_kind`): what is really shell
  syntax never opens the popup — positional parameters (`$1`), `$-`/`$_`,
  and the well-known uppercase environment variables (`is_common_env_var`:
  `PATH`, `HOME`, …). Lowercase-carrying queries always search (skill names
  are lowercase; the popup's fuzzy match folds case).
- **codex popup** (`skill_popup.rs`): one row per match — name, then a dim
  description in a column aligned to the widest visible name — max 8 rows,
  ↑/↓ move, Tab/Enter insert `$name` + a trailing space (reusing an existing
  following space — `advance_past_completion_separator`), Esc dismisses and
  remembers the token so it doesn't reopen.
- **codex submit** (`core/src/session/turn.rs`,
  `skills/src/selection.rs`, `ext/skills/src/fragments.rs`): the text goes
  to the model **verbatim**; at turn start codex re-scans it for `$token`s,
  resolves unambiguous names against the discovered skills, reads each
  `SKILL.md`, and injects one `<skill>…</skill>` user message per mention.
  Codex has no skill *tool*, so eager injection is its only way to load one.
- **Claude Code**: no `$` mentions at all — skills load through the `Skill`
  tool (progressive disclosure: a budgeted listing in context, the tool
  fetches the body on demand), or a `/skill-name` slash command.

## The mapping onto this codebase

**A plugin's skills keep its name** (`docs/extensions/plugins.md`): `hello:greet`, a
command `hello:hi`. So a mention name continues over codex's
`[A-Za-z0-9_-]` **and** over a `:` or a `.` that sits *between* two of
those (`mention_name_len`) — `$hello:greet` is one mention, while a `:` or a
`.` closing the word still ends it, so `$dataviz:` and `$dataviz.` query
`dataviz` as before.

The picker is a **fourth live-region band** below the box, exactly parallel
to the `@` file picker (`docs/input/file-search.md`) — but its matches derive
**synchronously** from the already-discovered `SkillRegistry`, so unlike the
file picker there is no async round-trip: the palette's derive-on-demand
shape (`app::COMMANDS`) with the file picker's token trigger.

**Submitting a mention rides the `Skill` tool, not codex's eager injection.**
This TUI already has Claude Code's `skill` tool with the two-text split
(`docs/extensions/skills.md`): the visible `● Skill(name)` cell, the body on
`ToolCall::context_output`, the Ctrl+D replay, the rollout round-trip, and a
subagent's own copy all come from it. So the mention stays plain text in the
message and the **guidance** makes the model call the tool:

- the `skill` tool's short description states the `$<name>` mention rule and
  says to load each skill only once while its instructions remain in context.
  It rides every request the tool does, so the `<system-reminder>` listing
  stays the bare roster and spends its budget on names and descriptions alone;
- verified live: `live_dollar_mention_loads_the_mentioned_skill`
  (`tests/live_openrouter.rs`) proves a real model answers a bare
  `Use $mixology — name a cocktail` by calling `skill("mixology")` and
  obeying the loaded body.

The deliberate divergence from codex: their injection is deterministic but
invisible (no cell, no record of *whether* the model needed it); the tool
path shows the user the load as the green `● Skill(name)` cell, keeps the
body out of the transcript, and asks the model to reuse a manual already in
context: the tool's description says so, and so does the line the loaded body
closes on. If the model calls again anyway, the executor returns only a short
successful "already loaded" reminder, with no disk reread or duplicate body
(`docs/extensions/skills.md`). An unmatched `$name` is a no-op in both designs — the
literal text reaches the model.

It also keeps the mention **literal in history**, which is what makes a
`/resume` or an Esc-Esc backtrack replay honestly: the message still reads
`$mixology` and the model re-decides. Previously loaded bodies replay through
their ordinary tool results; deduplication follows the bodies still present
in context, so backtracking past a load allows that skill to load again.

What the tool path trades away is determinism — it depends on the model
honouring the description's guidance — so that is measured rather than assumed.
Both live mention tests were run across five models (`openai/gpt-4o-mini`,
`anthropic/claude-haiku-4.5`, `qwen/qwen3.6-flash`, `deepseek/deepseek-v3.2`,
`openai/gpt-oss-120b`) via `ALTER_ZERO_LIVE_MODEL`, and all ten runs loaded
the mentioned skill — including
`live_an_embedded_mention_still_loads_the_skill`, whose prompt is the hard
case: the name dropped mid-sentence with no imperative, no "use", and no
occurrence of the word *skill* anywhere. That is the case that separates a
real mechanism from a prompt trick that only works on explicit phrasing.

When a skill has to load, the answer is **not** eager injection (which would
build a second path into the context, with its own cell, history item and
resume handling to re-earn). It is to pre-seed the call: the app writes the
`skill` call itself and the executor resolves it through this same path — same
cell, same records, no round trip, no compliance risk. That is what a message
that opens with `/name` does (`docs/input/slash-skills.md`). A mention leaves
the decision to the model, because it is not always a request: "don't bother
with `$dataviz` for this one" is a sentence codex's eager injection cannot
read and this design can.

### Pure core (`skills.rs` — beside the rest of the skill model)

- `SKILL_MENTION_PREFIX` (`'$'`), `COMMON_ENV_VARS` (codex's list).
- `mention_token(text, cursor) -> Option<MentionToken>` — the codex grammar
  above; `MentionToken { range, query }` is the `AtToken` of the `$` band
  (`range` spans the `$` through the name run, never trailing punctuation).
- `shell_flavored_query(query) -> bool` — the popup-side rejection, kept a
  separate predicate so the scanner stays a truthful parse.
- `SkillMatch { name, description, score, indices }` +
  `rank_skills(query, &[SkillMetadata])` — `file_search::fuzzy_match` on
  each **name**, best score first, ties keeping discovery (precedence)
  order via the stable sort; an empty query lists everything. No cap — the
  band windows with `centered_window`, the `/` palette's window.

### App state (`app/skill_picker.rs`)

- `App::skill_picker: Option<SkillPicker { selected, query }>` — the
  palette's shape: only the highlight is stored, matches derive on demand.
- `App::skills` (private) + `App::set_skills` — the boundary injects the
  registry's **enabled** snapshot beside every listing render
  (`tui::models::Session::sync_skill_listing`), so the picker, the listing
  and the tool set always agree. A skill only the user may start is not among
  the matches, since a mention asks the model to load it
  (`docs/input/slash-skills.md` *Who may start one*); with none left to
  mention, `$` is an ordinary dollar sign.
- `refresh_skill_picker(had_mention)` — `refresh_file_search`'s logic over
  `mention_token`: open on the None→Some transition (Esc-dismiss is sticky
  within the mention), reset the highlight on query change, close when the
  mention is gone. Suppressed in `!` shell mode (`$VAR` is real shell there)
  and while `skills` is empty.
- `skill_band_active()` — open **and** the cursor still in a usable mention:
  the rows derive from the live token, so a plain cursor move out of the
  mention hides the band and releases ↑/↓ before any edit closes the state.
- `skill_matches()` / `highlighted_skill_match()` / `move_skill_selection` /
  `accept_skill_selection` — the accept replaces the token with `$name`
  (sigil kept — it is what marks the mention in the submitted text) plus a
  separating space, **reusing** an existing following space rather than
  doubling it, cursor past the separator.

### Key dispatch (`App::on_key_conversation`)

`skill_open = skill_band_active()`, exactly parallel to the file picker's
arms and mutually exclusive with them by construction (a token starts with
exactly one sigil): Esc dismisses (sticky), ↑/↓ move, **Tab/Enter accept**
when a match is highlighted — otherwise they fall through, so an unmatched
`$query` still queues/submits. Every composer edit (Char, Backspace, Delete,
paste, image-attach) snapshots `had_mention` and re-derives the picker
beside the palette/shell/file refreshes; every composer-consuming path
(submit, queue, Ctrl+C clear, `/clear`, the composer-replacing pickers, the
Ctrl+R search, a recall) closes it beside `file_search`.

### Rendering (`ui/menu.rs`)

The band shares the palette's slot: `band_rows += skill_menu_rows`.

- `skill_menu_rows(app, width)` — the built line count of
  `skill_menu_lines`, the palette's `menu_rows` rule, so the reserved rows
  and the painted ones agree at every width: 0 closed
  (cursor-left-the-mention included), one placeholder row
  (`No matching skills`, inset to the names' column) on a miss, else the
  matches capped at `SKILL_MENU_MAX_ROWS` (5; longer lists scroll) and the
  counter under them.
- `skill_menu_lines(app, width)` — one row per match, windowed
  (`centered_window`, the `/` palette's window): ↓ walks the highlight down
  to the middle of the five rows, then the list scrolls under it, so the
  skills above *and* below it stay in view, sliding to an edge only where
  the list runs out (the first rows anchored at the top, the last flush with
  the tail). The edge-pinned `menu_window` it used before scrolled only once
  the highlight reached the bottom row, then held it there, hiding
  everything past it. The palette's `→` marker sits on the selection (the
  rest indent), then the skill as the message will say it, `$name`, with the
  query's matched bytes **bolded** (`file_menu_highlight` reused at offset 0),
  or the selected name bold whole while there is no query, as in the palette.
  The skill's own description follows in the palette's column
  (`MENU_DESC_COL`), `…`-cut at the width. One builder, `clipped_row`, draws a
  skill's row in both lists, so the two look alike but for the sigil and the
  `[Skill]` tag, which only a list of commands and skills needs
  (`docs/input/slash-skills.md` *The `/` menu*). The column was sized to the
  widest *visible* name before, so the descriptions shifted sideways as the
  list scrolled. The selected row lights up cyan whole, the rest dim (the
  palette's convention; `SKILL_MENU_*` in `ui/theme.rs`). Under the rows,
  the palette's dim `(n/total)` counter (`menu_counter_line`), hanging
  under the names: which match is highlighted, of how many the query
  matched — `(1/7)` on a bare `$` over seven skills, `(1/1)` once `$alp`
  narrows to one. A terminal too narrow to hold the whole counter goes
  without it rather than cutting a number, and a miss has nothing to
  count.

### The offline dummy and the demo

The `skills` scenario answers `$dataviz` mentions too
(`cue.mentions("$dataviz")` beside `"skill"` — `stream/dummy/scenario.rs`),
so the offline first run plays the real `● Skill(dataviz)` load for a
mention exactly as a live model would, and the smoke suite can drive the
whole round trip with no network.

## Testing

- `skills` (unit): the token grammar (mid-text, terminator, boundary rule,
  bare `$`), the shell-flavored predicate, ranking (fuzzy on names, stable
  ties, empty query = discovery order).
- `app` (unit): open/close/sticky-Esc/shell-mode suppression/no-skills
  inertness; selection move+wrap+reset; Tab/Enter accept (sigil kept,
  space reused, cursor seat) vs fall-through on a miss; mutual exclusion
  with the palette and the file picker; every consuming path closes it.
- `ui` (unit): row counts (closed/placeholder/capped at five), the row
  count equal to the painted lines at every width, the palette's columns
  (a skill's row the same in both lists), a name wider than its column, the
  `…` cut, matched-char bolding and the selected name's on a bare `$`,
  selection colours, the `(n/total)` counter (following the highlight, counting the
  query's matches, left out where the width cannot hold it), the centered
  window (the `→` on the middle row once there is room above it, anchored
  at the top and flush with the tail at the ends), `band_rows` inclusion,
  the cursor-left-the-mention hide.
- `stream` (unit): the `$dataviz` cue selects the skills demo.
- `scripts/smoke.sh` Phase 79: against a planted dir of seven skills —
  type `$`, the band lists the first five with descriptions in the palette's
  column over `(1/7)`;
  ↑ wraps to the last, the window following it, over `(7/7)`; ↓ wraps back
  to the first and three more steps put `delta-skill` on the middle row,
  `alpha-skill` scrolled out, over `(4/7)`; filter
  narrows to `(1/1)`; Tab completes the mention into the composer;
  submitting a mention plays the skill demo (the `● Skill(dataviz)` cell,
  nothing of the body inline).
- `tests/live_openrouter.rs` (`--ignored`), the two halves of the mention
  contract — both verified across the five models named above:
  `live_dollar_mention_loads_the_mentioned_skill` (an explicit
  `Use $mixology — …`) and `live_an_embedded_mention_still_loads_the_skill`
  (the name dropped mid-sentence, nothing else asking for a load).
