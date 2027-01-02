# `/settings` — the session settings menu

Every knob this app has was, until now, an environment variable you had to know
about before launch: `ALTER_ZERO_SHOW_THINKING`, `ALTER_ZERO_TOOLS`,
`ALTER_ZERO_CHECKPOINTS`, `ALTER_ZERO_TEMPERATURE`,
`ALTER_ZERO_PROJECT_DOC_MAX_BYTES`, plus a hard-coded `retry::MAX_RETRIES`, a
hard-coded `agent::MAX_TOOL_ITERATIONS`, and an always-on auto-compaction. `/settings` makes that inventory **visible and
changeable mid-session**, on the page `/skills` and `/login` share: an inline
picker that replaces the composer, type-to-search, and one keystroke per
change.

```
──────────────────────────────────────────────────────────────────────────────────────────
  Settings
  Changes apply at once and are saved for this directory

  ❯ Search by name or description

  Display                                      Hide thinking
  → Hide thinking        ✔ on                   on (default)   off
    Verbose output       ◯ off
    Show images          ✔ on                  Hide the model's chain-of-thought instead
    Image width            120                 of streaming it above the composer
    Auto-resize images   ✔ on
    Animate mascot       ✔ on
    Thread title         ✔ on
    Terminal title         thread + project
    (1/28)

  ↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close
──────────────────────────────────────────────────────────────────────────────────────────
```

## The settings

Twenty-eight rows, each one a knob the running session actually reads. Every one
is a short list of values, the default in **bold** here — there is no free-text
field anywhere, so ←/→, Enter and Space mean the same thing on every row and the
menu never needs an edit mode.

| Setting | Values | What it changes |
|---|---|---|
| **Hide thinking** | **`on`** / `off` | Whether the model's chain-of-thought streams in the live `● Thinking…` cell and collapses into a `Thought for …` line (`docs/rendering/thinking-stream.md`). `on` counts the thought into the token tally and drops its text, so neither the conversation nor Ctrl+O shows it. **On by default** (*Thinking is hidden by default*, below). Seeded from `ALTER_ZERO_SHOW_THINKING`. |
| **Verbose output** | **`off`** / `on` | Whether every read, search, listing, shell command, session step (`bashsend`, `bashwait`, `bashkill`, `bashlist`), MCP call and scratchpad edit keeps a cell of its own (`on`, the tool cells exactly as they always were) or a run of them folds into one collapsed line — `● Reading 2 files, listing 1 directory…` while it runs (a described command's own description, `● Run the test suite…`, while the row shows it), the dim `Ran 1 shell command, read 2 files, listed 1 directory (ctrl+o to expand)` once it is over, a `write`/`edit` in the session's scratchpad its own leading `made 1 scratchpad edit +55` clause (`docs/tools/tool-groups.md`). **Off by default**, Claude Code's non-verbose view; Ctrl+O shows every call whole either way. Cycling it purge-rebuilds, so the committed conversation changes shape at once. Seeded from `ALTER_ZERO_VERBOSE`. |
| **Show images** | **`on`** / `off` | Whether a pasted screenshot and the `read` tool's image reads are drawn as pictures in the conversation (`docs/rendering/images.md`). **Unavailable** when the terminal can't draw one, as **Image width** is. Cycling it purge-rebuilds, so committed pictures appear or vanish at once. |
| **Image width** | `60` / `80` / `120` | An inline picture's width **cap**, in columns — clamped to the terminal, and never used to blow a small picture up. Cycling it purge-rebuilds like **Show images**. |
| **Auto-resize images** | **`on`** / `off` | Whether a large picture is downscaled to 2000×2000 before it is **sent to the model** (`docs/rendering/images.md`). Nothing to do with the display, so the row stays available even on a terminal that can't draw. |
| **Animate mascot** | **`on`** / `off` | Whether the banner mascot blinks, glances and plays its own move while the conversation under it is empty — watching what is typed, napping when it is left alone, starting awake at a key — and in the `/mascot` picker's preview (`docs/screen/mascot-animation.md`). Read by the frame that poses the banner, so `off` puts it back to rest on the very next draw and schedules nothing: an idle session writes nothing to the terminal. Seeded from `ALTER_ZERO_MASCOT_ANIMATION`. Needs nothing from the host, so it is never unavailable. |
| **Thread title** | **`on`** / `off` | Whether the main conversation is named on the input box's top rule — a few words the model writes after every message you send, answering with the same title while the conversation stays on one subject (`docs/screen/thread-title.md`). Each message costs one small side request on the session's model (or `ALTER_ZERO_THREAD_TITLE_MODEL`), which runs beside the turn and never enters the conversation. `off` sends no request and shows no title, on the rule or in `/resume`, which lists conversations by their first message instead; on again, the title is back if it is still the same conversation. Read by the frame that draws the rule, so nothing is rebuilt, and by `/resume` and `/worktree`'s browser as they list. Seeded from `ALTER_ZERO_THREAD_TITLE`. Needs nothing from the host — the offline demo titles too — so it is never unavailable. |
| **Terminal title** | **`thread + project`** / `thread only` / `off` | Name the terminal tab or window with the visible thread title and the project, the thread alone or neither (`docs/screen/terminal-title.md`). The default shows the project until a thread title is available. Seeded by `ALTER_ZERO_TERMINAL_TITLE` (`1`, `thread`, `0`). |
| **Error retry** | `0` / `1` / `2` / **`3`** / `5` / `10` | How many times a request the provider **answers badly** (a `5xx`, a reset, a stall) is retried before the error surfaces (`llm::retry`, the `retrying n/N` status). A connection that cannot be made at all is not counted: it is **waited for**, every few seconds for as long as it takes, under the `Waiting for internet…` status (`docs/llm/offline.md`). `0` means never retry, the wait included. Was the fixed `MAX_RETRIES = 3`. Auto mode's safety check retries on the same budget (`docs/tools/permissions.md` *Reaching a verdict*) — silently, and without the wait: a verdict whose host cannot be reached asks the user instead. |
| **Tools** | **`on`** / `off` | Whether `bash`/`read`/`write`/`edit`/`agent` are offered to the model at all (`docs/tools/tools.md`). Seeded from `ALTER_ZERO_TOOLS`. Off also withdraws both halves of the `<system-reminder>` — the skills listing and the agent-type listing (`docs/agents/subagents.md`): a roster for a tool the request never carries is a dead end. |
| **Permission mode** | `manual` / `edit` / **`auto`** / `master` | The same posture Shift+Tab cycles (`docs/tools/permissions.md`) — the row is a second door onto one state, not a copy of it. **`auto` until a project saves another mode**, which it keeps per project in `permissions.json` rather than `settings.json`; seeded for a run, and never saved, from `ALTER_ZERO_PERMISSION_MODE`. |
| **Checkpoints** | **`off`** / `on` | Per-turn working-directory snapshots (`docs/sessions/checkpoint.md`). **Off until a directory turns it on** (`docs/config/per-directory-state.md`); seeded from `ALTER_ZERO_CHECKPOINTS`; **unavailable** when the store can't run at all (no git, no config home, or a cwd the feature refuses — see *Unavailable settings*). |
| **Auto compact** | **`on`** / `off` | Whether the loop runs the summarization turn on its own past 90 % of the context window (`docs/context/compact.md`). `/compact` by hand is unaffected. |
| **Auto recap** | **`5m`** / `10m` / `30m` / `1h` / `never` | How long the user is away, with nothing left for the agent to do, before the conversation is recapped unasked — where the work stands and what is next, in a few sentences (`docs/slash-commands/recap.md`). They are away from the moment the terminal loses the focus, or from their last key where it doesn't say. One small side request on the session's own model at its default thinking level, whose answer only the user reads. `never` leaves it to `/recap`, which works whatever the row says. Seeded from `ALTER_ZERO_AUTO_RECAP_SECS`, in seconds, `0` being `never`. Needs nothing from the host, so it is never unavailable. |
| **Prompt suggestions** | **`on`** / `off` | Whether the message the user is likely to send next is written into the empty input box after every turn, dim until Tab takes it (`docs/input/prompt-suggestion.md`). Each turn costs one small side request on the session's model (or `ALTER_ZERO_PROMPT_SUGGESTION_MODEL`), which never enters the conversation. `off` sends no request, stops one under way and hides the one there is; on again, it is back if the conversation still stands where it did. Seeded from `ALTER_ZERO_PROMPT_SUGGESTION`. Needs nothing from the host — the offline demo suggests too — so it is never unavailable. |
| **Project docs** | **`on`** / `off` | Whether the project's `AGENTS.md` files are re-read each turn into the context's leading user entry (`docs/context/project-doc.md`). Seeded from `ALTER_ZERO_PROJECT_DOC_MAX_BYTES=0`. |
| **Hooks** | **`on`** / `off` | Whether the lifecycle hooks the user trusted run — the user's `~/.alter-zero/hooks.json` and a project's — around tool calls, turns, and the session boundaries (`docs/extensions/hooks.md`). **On until a directory turns it off** (`docs/config/per-directory-state.md`); each hook runs once it is trusted in the startup review (`docs/config/config-review.md`); seeded from `ALTER_ZERO_HOOKS`; **unavailable** when no hooks file resolved or it had nothing runnable in it. |
| **Skills** | **`on`** / `off` | Whether the `skill` tool is offered and the `<system-reminder>` listing rides the context (`docs/extensions/skills.md`). Seeded from `ALTER_ZERO_SKILLS`; **unavailable** when no `SKILL.md` loaded — there is nothing to turn on. |
| **MCP** | **`on`** / `off` | Whether the MCP servers connect and the model is offered their tools and instructions (`docs/extensions/mcp.md` *MCP off for the session*). **On until a directory turns it off**, the Hooks posture. Off stops every server, and each keeps its own `/mcp` enabled or disabled state, so turning the row back on brings back exactly the servers that were enabled; `/mcp` still opens and says MCP is off. Seeded from `ALTER_ZERO_MCP`; **unavailable** when no server is declared in the user's `mcp.json` or a project's. |
| **Image generation** | **`on`** / `off` | Whether the `imagegen` tool — images made with the ChatGPT Codex sign-in, whatever provider the chat runs on — and the built-in `imagegen` skill that teaches it are offered (`docs/tools/imagegen.md`). **On until a directory turns it off**, the MCP posture; it rides **Tools** like **Skills** does. Seeded from `ALTER_ZERO_IMAGEGEN`; **unavailable** without a ChatGPT Codex sign-in. |
| **Tool search** | **`auto`** / `on` / `off` | Whether the MCP tools' schemas ride every request or wait for the model to search for them (`docs/tools/tool-search.md` *When tools defer*): `auto` leaves them out once they add up to more than 10,000 tokens or 5% of the context window, whichever is smaller, `on` always does, and `off` never does. The model then sees each tool's name in the `<system-reminder>` and loads the few a task needs with `toolsearch`. Where the provider loads a tool itself, anything but `off` also leaves out the built-in companions until a result names them, but on Anthropic, whose API refuses a result that loads one beside its text (`docs/tools/tool-search.md` *Built-in tools*). Cycling it rebuilds the backend, so the next request's `tools` change once, a prefix rewrite the user asked for, like a `/model` switch. Seeded from `ALTER_ZERO_TOOL_SEARCH` (`auto`, or a switch's on and off words); **unavailable** when no MCP server is declared and the model loads no tool itself (`SettingAvailability::native_tools`), since then it has nothing to change. With **Tools** off it stays available, as **Skills** and **Image generation** do, and waits. |
| **Temperature** | **`default`** / `0.0` / `0.3` / `0.5` / `0.7` / `1.0` | The sampling temperature every request carries; `default` sends none and leaves it to the provider. Seeded from `ALTER_ZERO_TEMPERATURE`. |
| **Max tool calls** | **`no limit`** / `5` / `10` / `20` / `50` / `100` | How many tool **calls** one turn may run before it stops (`llm::agent::run_agent`'s cap). **No limit is the default**, and `0` in `settings.json` — see below. |
| **Ask timeout** | `5m` / **`10m`** / `20m` / `30m` / `1h` / `never` | How long an `AskUserQuestion` question waits on an **idle** user before it resolves unanswered and the agent keeps working on its own judgment (`docs/tools/ask.md`) — any key press or paste starts the wait over, and the modal's closing rule counts it down. `never` stops the clock. Seeded from `ALTER_ZERO_ASK_TIMEOUT_SECS` (seconds, `0` = never), whose odd values still read whole (`1m 30s`). Read where it is used: the draw tick reads it on every reading of the idle clock, so a new value applies to a wait already running and `never` stops it at once. |
| **Announcements** | **`on`** / `off` | Whether news and questions from the Alter Zero team are fetched once a day and the newest stands on one line over an idle input box until it is dealt with (`docs/distribution/announcements.md`: a `GET` with no id and nothing about you; only an answer you send says anything back). `/announcements` opens them. **Per user, not per directory**: persisted in `announcements.json`, never in `settings.json`. Seeded from `ALTER_ZERO_ANNOUNCEMENTS`; **unavailable** while **Telemetry** is off, since both are the one collector, without a config home, and whenever the variable forbids it. |
| **Show tips** | **`on`** / `off` | Whether a dim `⎿  Tip: …` row hangs off the status line once a turn has run three seconds — a key or command worth knowing, the next in the catalog each turn (`docs/screen/tips.md`; Claude Code's `spinnerTipsEnabled`). **Per user, not per directory**: persisted in `tips.json` beside the walk's position, never in `settings.json`. Seeded from `ALTER_ZERO_TIPS`, which — not being a privacy switch — never withdraws the row. Needs nothing from the host, so it is never unavailable. |
| **Update check** | **`on`** / `off` | Whether the app asks the repository once a day whether a newer release is out and says so under the banner (`docs/distribution/update.md`: one `HEAD` of `/releases/latest`, answered by a redirect whose tag is the version — no body, no install id, nothing about you; the card names the release, `alter-zero update` and the off switch, once a day, never mid-reply). **Per user, not per directory**: persisted in `update.json`, never in `settings.json`. Seeded from `ALTER_ZERO_UPDATE_CHECK`; **unavailable** without a config home (nowhere to remember the day) **and whenever the variable forbids it** — the Telemetry rule, an environment that says no withdraws the row. `alter-zero update` on the command line is the user's own request and runs regardless. |
| **Telemetry** | **`on`** / `off` | Whether the anonymous daily usage ping is sent (`docs/distribution/telemetry.md`: a random install id, the app version and how it was installed, the system, the terminal, and the machine's rounded size — never a prompt, path, model or key; the collector notes the country, never the address). **Per user, not per directory**: persisted in `telemetry.json`, never in `settings.json`. Seeded from `ALTER_ZERO_TELEMETRY`, outranked by `DO_NOT_TRACK=1`; **unavailable** without a config home (nowhere to keep the install id) **and whenever either variable forbids it** — alone among the rows, an environment that says no withdraws the row rather than merely seeding it, since an opt-out a keystroke could undo is not one (`docs/distribution/telemetry.md`). |

### The ceiling counts calls, not rounds

It has to. A round can request a whole **parallel batch**
(`docs/tools/parallel-tools.md`) — ask a model to run six commands and it answers
with six `tool_calls` in one round — so a per-round counter let a single round
overspend the ceiling several times over: `Max tool calls 5` really ran 15, the
reported bug. `run_agent` therefore spends the budget **per call**. What the
user starts is outside it: the `skill` call the app makes for a message that
opens with `/name` is not counted (`docs/input/slash-skills.md`).

A round the budget can only partly afford is **clamped** rather than refused
whole: as many of its calls as fit run, in the model's own order, and the rest
resolve as red cells reading `Not run: this turn had already spent its
tool-call limit.`
Refusing the whole round would be simpler, but a model that opens with a batch
wider than the entire ceiling would then do nothing at all and just error.
Every refused call is still *answered* with that same text, so the stored
message list keeps a `tool` result for every `tool_call` — what a strict
provider requires of the next request, a `/resume`, or an agent continuation.

The turn then ends on a red notice that carries the whole story, because the
user meets it with nothing else on the row to explain it — no cell above, no
hint below:

```
● Stopped after 5 tool calls — this turn hit the "Max tool calls" limit before
  the model finished. Run /settings to raise it, or set it to "no limit".
```

What stopped, **why** (a ceiling the user set — not a model or provider
failure, which is what a bare `stopped after 5 tool calls` read like), and
**how** to change it, naming the row's own label so it can be found.

**That error is also how the model finds out.** A `Role::Error` notice derives
into an `[error] …` **user** entry in the context (`crate::context`), so the
next turn's window already reads:

```
user:
  [error] Stopped after 5 tool calls — this turn hit the "Max tool calls"
  limit before the model finished. Run /settings to raise it, or set it to
  "no limit".
```

Which is why the refused calls' own results stay one bare sentence. Putting the
advice there too would say the same thing twice — and a clamped batch refuses
several calls at once, so it would be several paragraphs of screen *and* of
context window for one fact:

```
tool:
  Not run: this turn had already spent its tool-call limit.
```

One place for the advice, one place for the fact. Asked "why did that stop?" on
the next turn, the model reads both and answers with the reason and the
setting.

### Why **Max tool calls** defaults to none

The library keeps `agent::MAX_TOOL_ITERATIONS = 20` as a backstop against a
model that loops forever, and that is the right default for an embedder with no
one watching. It is the wrong one for this app: a cap that trips mid-task
abandons the work half-done — files half-written, a migration half-applied —
and the user is sitting right there with **Esc**, which stops a turn instantly
and keeps everything that streamed. So the app ships uncapped, and the ceilings
are there for anyone who wants a hard one. The row reads `no limit`, since the
bare `0` that `settings.json` keeps says that a turn may run no tool at all, and
renders in the dim "off" colour, like `off`: the limiter is switched off.

### Unavailable settings

A knob can be **unavailable** rather than merely off: checkpoints are not
supported on native Windows. On Unix they need a `git` on `PATH` that runs, a
config home, a cwd the feature will snapshot (`checkpoint::cwd_scope`
— not `/tmp`, `~`, `~/.alter-zero`, or a system tree), and a working tree small
enough for the per-turn cost budget (the pre-flight probe, which retires the
store with `CheckpointStore::disable` when it isn't). Only one of those can
change mid-session: the launch looks for git without running it
(`docs/performance/startup.md`), so a session started with checkpoints off asks
whether it runs when the row is turned on, and a git that does not run takes
the row away then.

Such a row reads `– unavailable`, whatever its saved value is, and why stands in
the preview where its values would be, with what would change that where the
user can (`SettingKey::unavailable_reason`):

```
  Extensions                                   Image generation
  → Image generation     – unavailable         Unavailable — it needs a ChatGPT sign-in
    Tool search          – unavailable         (/login, then Sign in with an account)
```

Changing it anyway raises the same words as a toast (`SettingKey::refusal`:
`Can't change Image generation: it needs a ChatGPT sign-in …`), and it is never
written to the settings file — so a session in `~` doesn't persist "checkpoints
off" into every later project. [`SessionSettings::availability`] carries the
boundary's verdict, injected at bootstrap like the clock.

Every row that can be unavailable has a reason, held by a test. It was a toast
alone, on **Image generation** alone; the other rows read `false (unavailable)`
and left the user to find out what was missing.

**Terminal title** is unavailable under GNU Screen and in Herdr with reporting
disabled. When the menu opens, the session checks for a title writer and leaves
the directory's saved preference alone.

## The shape

`SettingsPicker` is `ModelPicker`'s sibling: it lives in `App` as an
`Option<SettingsPicker>`, renders **inline** (replacing the composer, never an
alternate screen), and owns every key while open. Its rows are derived on demand
from the live state — `App::setting_rows()` — rather than stored, exactly as the
`/model` picker derives its matches, so the value column can never drift from
what the session is actually doing.

The page is the one `/skills`, `/login` and `/logout` show
(`model_view::StatusListPage`, `docs/architecture/view-flow.md` *A picker's
page*): the search line, the names over a status column, the counter, and the
highlighted row described beside them. It was the last picker still drawn as a
bare list — a column of `true` and `false`, five rows of twenty-six, and the
right half of the terminal empty — and it could not say what a setting offers,
what it started from, or how far a change reaches. The page adds what a setting
has that a skill does not:

- **A value reads as a state.** A switch is `✔ on` or `◯ off`, the marks the
  family gives anything that is on or off, and any other value sits under the
  words with no mark (`  120`), so the column reads down as one. A value that
  leaves a feature unset or never run (`0`, `no limit`, `default`, `never`) is
  dim, as `off` is. `settings.json` keeps `true` and `false`; only the words on
  screen, the confirming toast's among them, are `on` and `off`.
- **The values a setting offers** stand under its name in the preview, a chip
  each, the one in force lit (`model_view::chip`, the ask modal's and
  `/plugins`' chip) and the one a fresh directory starts on tagged
  `(default)`. Twenty-six rows used to give up their choices one Enter at a
  time. The strip stays on the row under the title whichever setting is
  highlighted, so ↑/↓ never move it; one too long for the column wraps
  between chips. A value the menu does not offer, set by an environment
  variable or by hand, is the first chip, lit. It reads in full, because the
  row finds the value in force by its text: a temperature of `0.99` rounded to
  `1.0` would light a chip it is not at, with nowhere for → to go.
- **Groups.** The rows are listed under five headings (`SettingGroup`):
  *Display*, *Agent*, *Context*, *Extensions* and *App*. A heading is a row of
  the list's window, and the one the window has scrolled past stays on its
  first row, so the highlighted setting's group is always named. A heading
  always has a row under it: one that would end the window waits for its first
  setting, and the two come in together. A search lists its matches bare.
- **How far a change reaches** is in the subtitle: `… are saved for this
  directory` (`SETTINGS_SUBTITLE`), and `… for every directory` while the
  highlight is on one of the three rows that are the user's own
  (`SettingKey::per_user`, the *App* group; *Persistence*, below). Both fit a
  60-column terminal on one row, so the page never moves between them.

The list column is sized for every label and every value the menu could show
(`SETTINGS_VALUE_COLS`, held to `SessionSettings::choices` by a test), so
nothing typed, scrolled or changed moves the preview. Two groups of numbers
follow from the preview beside it:

- **The window** is nine rows (`SETTINGS_BESIDE_MAX_ROWS`): with the counter,
  ten, as tall as the tallest preview there is, so the page is nineteen rows
  at every selection and ↑/↓ move nothing but the highlight. Nine is also the
  whole first group under its heading, which is what the page opens on. The
  family's five (`SETTINGS_MENU_MAX_ROWS`) would leave the list half the
  height of what stands beside it.
- **The preview** needs 33 columns (`SETTINGS_PREVIEW_MIN_COLS`), which with
  the list's 43 and the gap of four is a terminal of exactly 80.

On a terminal narrower than that the preview goes under the list, which is
then the family's five rows, and the page wraps its description whole:

```
────────────────────────────────────────────────────────────────
  Settings
  Changes apply at once and are saved for this directory

  ❯ Search by name or description

  Display
  → Hide thinking        ✔ on
    Verbose output       ◯ off
    Show images          ✔ on
    Image width            120
    (1/28)

  Hide thinking
   on (default)   off

  Hide the model's chain-of-thought instead of streaming it
  above the composer

  ↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close
────────────────────────────────────────────────────────────────
```

The hint offers what the keys do now (`settings_hint`): no `↑/↓` over one
match, no change on a row that cannot change, `Esc to clear` while there is a
search. A narrow row gives up the move and then the arrows, never the key that
closes. A search that matches **nothing** has no count and nothing to
describe, so those slots collapse to a single gap — `rule · header · gap ·
❯ search · gap · No matching settings · gap · hint · rule`.

The whole page is one line builder (`settings_view_lines`), its height the
built line count (`docs/architecture/view-flow.md`).

### A terminal too short for the page

Bottom-anchoring the page on a terminal shorter than it kept the description
and the hint while the search line and the highlighted row flowed into
scrollback — on twelve rows the row Enter would change was off screen. So the
page takes the rows it may have and is the first of these that fits them
(`first_page_that_fits`, the family rule in `docs/architecture/view-flow.md` *A page that
sheds rows before it flows*):

1. the whole page;
2. the same page with the description cut on a `…`, to the height of the list
   beside it or to one row under it;
3. the window one row shorter at a time, from nine (or five) down to three
   (`COMPACT_LIST_ROWS`), as `/model`'s gives way, the preview cut to stand no
   taller than the list. The headings go once the window is under five rows
   (`GROUPED_LIST_MIN_ROWS`), and the description goes before the values do;
4. the compact page under the header, twelve rows
   (`compact_page_with_header`);
5. the same compact page without the header, the `/theme` and `/skills` one
   row for row:

```
──────────────────────────────────────────────────────────
  ❯ Search by name or description
  ↑ 8 more above
    Tools                ✔ on
  → Permission mode        auto
    Checkpoints          ◯ off
  ↓ 15 more below
  ←/→ or Enter/Space to change · Esc to close
──────────────────────────────────────────────────────────
```

The preview, the headings and the counter yield, and a `COMPACT_LIST_ROWS` (3)
window sits between the reserved overflow slots (`model_compact_list`), each
blank when nothing is hidden that way, so the page is one height at every
selection — no blank row hugs either rule (`docs/architecture/view-flow.md` *The frame
hugs its content*). ←/→ and Enter change the highlighted setting here too, its
value beside its name. On a terminal too narrow for a label and a value the
label is `…`-cut, and then a switch's mark stands for its word.

On a terminal shorter still the compact page sheds what is left one row at a
time and never its search line (`docs/architecture/view-flow.md` *Below the compact
page*): the `↑`/`↓` pair, the top rule, the rows down to the highlighted
setting, the bottom rule and the hint. The rungs move the search line up, so
the cursor's seat finds it in the built page (`view_prompt_row`) rather than
pinning it to a row; a search matching nothing sheds the same way, keeping what
was typed.

### Keys

| Key | Effect |
|---|---|
| ↑/↓, PageUp/PageDown, Home/End | Move the selection (↑/↓ wrap at the ends — ↓ past the last row lands on the first, ↑ from the first on the last; the jumps clamp) |
| **←** / **→** | Move the highlighted setting to the value before or after the lit one, stopping at the ends of its strip |
| **Enter** / **Space** | Cycle the highlighted setting to its next value, from the last back to the first |
| printable characters | Type into the search (Space is *not* one of them — it's the cycle key) |
| a paste | Goes into the search on one line, spaces and all (`docs/input/paste.md`) |
| Backspace | Pop the search |
| Esc | Clear a non-empty search, else close |
| Ctrl+C | Close |

←/→ stop where Enter wraps because a strip has ends, as `/effort`'s slider does
(`docs/architecture/tui-design.md` *Keys*). It matters most on **Permission
mode**: ← from `manual` stays there, and never lands on `master`.

Space cycling is why a space can't be typed into the search. One word is
enough: it is matched case-insensitively as a substring of the label *and* the
description, so `perm` finds `Permission mode` and `agents` finds `Project
docs`. A label copied whole, `Verbose output`, is pasted.

## What happens on a change

`App::change_selected_setting()` moves the pure value — to the next one
(`SessionSettings::cycle`) or one along its strip (`SessionSettings::step`) —
and returns an [`Action`] for the loop, which is where every knob is actually
*applied*:

- **Permission mode** returns the existing `Action::SetPermissionMode`, so it
  goes through the one path that mirrors the mode onto the gate, sweeps the
  requests the new mode now covers, and persists this project's entry.
- Everything else returns `Action::SettingChanged(key)`, and
  `tui::settings::Session::apply_setting` does the work:
  - **Tools**, **Error retry**, **Temperature** and **Max tool calls** rebuild
    the backend (`ModelSession::set_tools` / `set_max_retries` /
    `set_temperature` / `set_max_tool_calls` — the `/model` switch's rebuild, so
    the whole shared attachment set is re-attached, and a subagent inherits the
    same budgets).
  - **Checkpoints** flips `CheckpointStore::set_enabled`, which can only ever
    turn a *capable* store on or off. Turned on over a git that does not run,
    the row goes unavailable and the toast is its refusal, not a value.
  - **Hooks** rebuilds too: the sink is attached per backend build, so
    flipping the row genuinely stops (or starts) the next turn consulting the
    user's commands rather than leaving a second flag to drift
    (`docs/extensions/hooks.md`).
  - **Project docs** reloads (or drops) `App::user_instructions` at once, so
    Ctrl+D shows the change before the next turn.
  - **Skills** does both halves, because the feature has two: the tool rides
    the backend build (so the row rebuilds it) and the listing rides the
    context (so the row re-renders `App::skill_listing`). Flipping it off
    leaves the discovered set in memory, so flipping it back on costs no
    rescan (`docs/extensions/skills.md`).
  - **MCP** switches the session's MCP manager (`McpManager::set_active`,
    `Session::apply_mcp_setting`). Off drops every connection — each stdio
    server stopped — and withdraws the servers' tools and instructions at
    once: the next turn's backend is rebuilt without them and the reminder
    re-rendered. On connects every server enabled in `/mcp`, the backend
    gaining each one's tools as its connect lands, opens the review's servers
    page over project servers waiting for it, and names a config problem the
    startup kept quiet about (`docs/extensions/mcp.md`).
  - **Image generation** rebuilds the backend when the tool set flips
    (`ModelSession::set_imagegen`) and rescans the skills, since the built-in
    `imagegen` skill is read only while its tool is offered
    (`docs/tools/imagegen.md`). **Tools** rescans for the same reason.
  - **Tool search** rebuilds the backend (`ModelSession::set_tool_search`),
    whose tool set decides which MCP tools defer, then re-renders the
    reminder's listing of them from it (`docs/tools/tool-search.md`).
  - **Verbose output** purge-rebuilds the conversation, the **Show images**
    rule: every committed read, search and shell command changes shape — a
    cell per call, or one collapsed line — and the rebuild repaints them from
    history. Turning it on first lets go of an open group, so the calls it
    held come back as cells of their own (`docs/tools/tool-groups.md`).
  - **Auto recap** needs nothing either: the loop bottom reads the row
    through `App::recap_wait`, so `never` ends a wait under way and drops a
    recap nobody asked for that is being written
    (`docs/slash-commands/recap.md`). **Prompt suggestions** is read there
    too, and by the frame that draws the empty box
    (`docs/input/prompt-suggestion.md`).
  - **Hide thinking** and **Auto compact** need nothing beyond the pure flag:
    `tui::stream` consults `App::settings().show_thinking()` per phase, and
    `App::compaction_window` gates on the flag — the loop bottom configures
    the running turn's compaction slot from it, so off stops a turn
    compacting at its next round top and lets a background summary go
    (`docs/context/background-compaction.md`).
  - **Animate mascot** needs nothing either: the frame that poses the banner
    reads the row (`App::banner_pose`), so off repaints it at rest on the
    next draw and no further frame is scheduled, and on picks the animation
    up where its clock is (`docs/screen/mascot-animation.md`).
  - **Show tips** writes its own file — `tips.json`, beside the walk's
    position (`docs/screen/tips.md`) — and needs nothing else: `App::tip` reads the
    row every frame, so the row under the status line goes (or comes) at the
    next draw, mid-turn included.
  - **Update check** writes its own file too — `update.json` — and turning
    it on takes today's step at once: a newer release the file already knows
    of is announced, and the day's request is sent when none has run
    (`Session::apply_update_setting`, `docs/distribution/update.md`); turning it off sends
    nothing more.
  - **Announcements** writes `announcements.json`, and turning it on looks for
    news at once when today's look is still to come
    (`Session::apply_announcements_setting`,
    `docs/distribution/announcements.md`); turning it off takes the line down
    at the next draw.
  - **Telemetry** writes its own file — `telemetry.json`, beside the install
    id — instead of this directory's `settings.json` entry, and turning it on
    sends today's ping at once when none has gone
    (`Session::apply_telemetry_setting`, `docs/distribution/telemetry.md`); turning it off
    sends nothing more, and takes **Announcements** with it.

Every change confirms with a transient toast (`{label}: {value}`, the value in the
page's words: `Verbose output: on`) and persists.

Like `/model` and `/login`, `/settings` is **available mid-turn** — it only
replaces the composer, and a rebuild rebinds the *next* turn's backend while the
running one streams on its own thread, untouched. "Only the composer" is
literal (updated 2026-08-08): the streaming strip — the running tool's live
cell, the status line, the queued messages, the toast — keeps its rows above
the menu's frame, so opening `/settings` mid-turn never hides the turn it was
opened beside. `settings_height` reserves `ui::layout`'s `strip_above_rows`
over the menu's own `settings_rows`, and `render_live` paints the strip above
it through the shared `view_split`. See `docs/llm/llm.md` (the reported bug, first
fixed for the ↓ manager band in `docs/tools/background.md`).

## Persistence

`~/.alter-zero/settings.json`, its own file beside `config.json` (the `/model`
selection) and `permissions.json` (the per-project rules) — one file per feature
that owns it, so a write can never clobber a neighbour's state — and, like both
of those, keyed **per working directory** inside (`docs/config/per-directory-state.md`):
the knobs you set in a project are that project's. The format is pure
([`settings::SettingsFile`]: one [`settings::SessionSettings`] entry per
directory under `projects`, every field optional and skipped when it equals
the default, over the file's top-level keys — the **seed** a directory with no
entry starts from, which is also the whole of a file written before settings
were per directory, so a saved file keeps applying everywhere until a directory
changes something). The read/write is the boundary's
(`tui::config::load_settings_file` / `save_setting`), best-effort like the
others: a read-only home must never kill the TUI. Each entry reads as a **diff
from the defaults** — only what you actually changed is in it:

```json
{
  "projects": {
    "/home/user/work/api": {
      "hide_thinking": false,
      "error_retry": 5,
      "temperature": 0.7
    }
  }
}
```

An entry is a whole blob, never a layer over the seed (the diff format cannot
tell a `true` left at its default from one deliberately chosen), and it is
kept even once it equals the defaults — dropping it would let the seed back in.

**Telemetry**, **Update check**, **Announcements** and **Show tips** are the
four rows that are not in this file at all. An opt-out that applied only to the
directory you happened to be in would be a surprise, so their values live in
`telemetry.json`, `update.json`, `announcements.json` and `tips.json`
(`docs/distribution/telemetry.md`, `docs/distribution/update.md`,
`docs/distribution/announcements.md`, `docs/screen/tips.md`) — each field is `#[serde(skip)]` on
`SessionSettings` and `copy_value` never moves it (the `PermissionMode`
pattern); `apply_setting` writes each to its own file, and none of them
ever moves into this directory's entry.

Precedence at startup is the same rule the rest of the app follows — **the
environment wins**: an explicitly set `ALTER_ZERO_*` variable overrides the saved
value for that one setting (`tui::config::apply_setting_overrides` — including
`ALTER_ZERO_HOOKS`, which seeds the **Hooks** row the way `ALTER_ZERO_TOOLS`
seeds **Tools**, `ALTER_ZERO_MCP`, which seeds **MCP** the same way, and
`ALTER_ZERO_IMAGEGEN`, which seeds **Image generation**,
`ALTER_ZERO_TOOL_SEARCH`, which seeds **Tool search**, and
`ALTER_ZERO_ASK_TIMEOUT_SECS` and `ALTER_ZERO_AUTO_RECAP_SECS`, which seed
**Ask timeout** and **Auto recap** with a number of seconds, `0` for `never`).
Anything neither set nor saved takes its default.

And, as with `ALTER_ZERO_MODEL`, the environment **never sticks**. A save is a
read-modify-write over the file itself: the directory's entry is re-read (else
the seed), **only the key the user changed** moves across from the live blob
(`SessionSettings::copy_value` / `SettingsFile::record_value`), and the entry
is written back. Writing the merged live blob instead would have quietly
persisted an override set for one run: turn `Error retry` up in a shell that
happens to export `ALTER_ZERO_TOOLS=0`, and every later session in that
directory would have started with tools off.

### Thinking is hidden by default

**Hide thinking** started off: every thought streamed over the box and left a
`Thought for …` line behind. It is now on, so a new session shows
the reply and the work, and the status line's `Thinking for Ns` clause is the
sign that the model is thinking. A directory that wants the thoughts turns the
row off with one cycle, recorded there as `"hide_thinking": false`; the same
key at the top level of the file shows them in every directory without an
entry, and `ALTER_ZERO_SHOW_THINKING=1` shows them for one run.

A file saved under the old default holds no `false` (it was the value left
out), so its directories take the new default. A saved `true` still reads, and
is left out the next time that entry is written.

### Hooks and checkpoints default to off

**Checkpoints** run a whole-cwd `git add -A` before the first frame, so they
are **off** until a directory turns them on: a checkpoint store for a tree
you opened once to read a file cost seconds at startup and a copy of the
tree under `~/.alter-zero`. The opt-in is one cycle in the directory that
wants it, recorded there as `"checkpoints": true`. **Hooks** are **on**, and
each hook — the user's or a project's — runs once it is trusted in the
startup review (`docs/config/config-review.md`); a directory opts out with one cycle,
recorded as `"hooks": false`. `ALTER_ZERO_HOOKS` / `ALTER_ZERO_CHECKPOINTS`
seed either for a run without saving anything — which is how `smoke.sh`'s
hooks and checkpoint phases get them. **MCP** follows Hooks: on, each server
still connecting only once it is enabled (a project's in the startup
review), and a directory that wants none of them opts out with one cycle,
recorded as `"mcp": false`.

## Testing

The pure model (`src/settings.rs`), the picker state (`src/app/settings.rs`)
and the renderer (`src/ui/settings_view.rs`) are unit-tested. The boundary —
the backend rebuild, the checkpoint flip, the file write — is covered by
`scripts/smoke.sh` Phase 67, which opens the menu, reads its groups and the
values beside the list, searches, changes a value with ←, → and Enter, checks
the toast, the reach of a per-user change and the reason an unavailable setting
gives, and finds the value again in a second process; Phase 109 drives the
per-directory half (a knob cycled in one directory, the defaults in the next,
both against one config home); Phase 139 opens it on a 12-row terminal and
walks its compact page; Phase 146 cycles **Verbose output** over a collapsed
read/search group and checks the rebuild unfolds it
(`docs/tools/tool-groups.md`); Phase 152 cycles **MCP** off and on against a
scripted server and checks it stops, stays off across a relaunch, connects
again, and that `ALTER_ZERO_MCP=0` is never saved (`docs/extensions/mcp.md`);
Phase 190 cycles **Tool search** against a stub provider and checks the next
request and the reminder change with it (`docs/tools/tool-search.md`).
