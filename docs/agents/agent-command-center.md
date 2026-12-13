# The agent command center — `←` for agents

Codex CLI's agent command center, ported: **←** on an empty composer, or
`/agents`, opens a page listing the conversation and every agent it
started, with tabs that sort them by what they are doing. From it, **Enter**
opens one, so you can watch it or talk to it, and **x** stops or clears one.
It is the footer roster's big sibling. The roster is a one-row-per-agent
glance that walks with ↓ (`docs/agents/agent-tool.md`). The page has room for
the counts, for what the highlighted agent is doing, and for the agents the
roster has already let go.

```
──────────────────────────────────────────────────────────────────────────
  Agent command center
  This conversation and its agents — open one to follow its work or talk
  to it

   All 4   Working 2   Ready 1   Inactive 1

  ❯ ● main                       Working
    ◯ Fetch weather in Warsaw    Working  48s
    ◯ Fetch time in Manila       Ready    1m 2s
    ◯ Explore the wrap code      Stopped  12s

    general-purpose agent · 4 tool uses · 16.5k tokens
    Bash: curl -s https://wttr.in/Warsaw
    Task: Fetch current weather and time in Warsaw and report both

  ↑/↓ to select · Enter to view · x to stop · Tab to filter · Esc to close
──────────────────────────────────────────────────────────────────────────
```

## What a row is

In codex a row is a **task**: a root session, which may be running on
another backend, with the subagents it spawned folded into it. One process
here runs one conversation, and the conversations running beside it are its
subagents, each with its own transcript and its own composer
(`docs/agents/agent-tool.md` *the agent session view*). So the rows are:

- **`main`**, the conversation itself, always first. Enter on it from an
  agent's view goes back to the main conversation.
- **The roster's agents**, in the order the footer lists them: the running,
  and the settled still lingering there (`AGENT_LINGER`).
- **The retired agents**, newest first: those the roster swept after their
  linger. The roster keeps the newest `AGENT_RETAINED_MAX` of them with
  their transcripts so the lead can resume them (`docs/agents/agent-tools.md`
  *Retention*), and before this page nothing showed them to the user again.
  Enter on one brings it back onto the roster and opens its view. Once the
  view closes it lingers and retires again, as any settled row does.

An agent the user cleared with a second **x** is gone from both the roster
and the page. It is still retained for the lead, and a resume brings it
back (`App::resume_agent` unhides it).

The rows are **derived on every frame** (`App::agents_rows`) from the
roster, the retired list and the turn state, never kept as a second copy.
The page stores only its filter and the **id** of the highlighted row, so
the highlight stays on the same agent while rows change state and move
between tabs. It opens on the conversation on screen: `main`, or the agent
whose view is open. When the highlighted row leaves the filter on its own,
the first row listed takes the highlight, as codex's selection does. When
the user's own `x` takes it away (a clear, or a stop on the Working tab),
the next row takes it, or the one before at the end of the list, so a run of
`x` walks down the list rather than jumping back to the top.

## Status

Each row is in one of three groups, the tab it lists under:

| group | `main` | an agent | its row reads |
| --- | --- | --- | --- |
| **Working** | a turn is running | `Pending` or `Running` | `Working` |
| **Ready** | no turn is running | `Done`: its answer is in, and a message continues it | `Ready` |
| **Inactive** | — | `Interrupted` or `Failed` | `Stopped` or `Failed` |

The tab names are codex's, as is the rule that a row's word is its tab's.
The Inactive tab is the exception: there the row says why it ended, as
codex's `Error` does.

**There is no "Needs you" tab.** In codex an agent waiting on an approval
sits unseen until the user visits it, and that tab is how the user finds
it. Here a subagent's permission prompt opens at once over whatever is on
screen, the agent's own view or this page included, and owns every key
until it is answered (`docs/tools/permissions.md`). So no agent is ever
waiting on the user where the page could show it, and a tab that is always
empty would only cost a column.

The bullet is the roster's (`ui::agent_list_lines`). The filled `●` marks
the conversation on screen, which is `main` or the agent whose view is
open, and `◯` marks the rest. A settled agent's bullet is green when it
finished and red when it was stopped or failed. Running and waiting rows
stay dim, since only a resolution lands as colour.

## The page

A **menu**-family page that replaces the composer
(`docs/architecture/tui-design.md`), built from `/worktree`'s list of
checkouts (`ui::worktree_view`). It uses that page's frame and blocks
(`model_view::framed`, which the two now share), its
`❯` row with dim facts beside it, the highlighted row's detail under the
list, and its shedding ladder. Its rows come from the roster
(`ui::agent_list_lines`), and its hint dialect from the ↓ manager
(`BG_LIST_HINTS`).

- **The header** is the title `Agent command center`, codex's words, over a
  dim subtitle that says what opening a row does.
- **The tabs** read `All N   Working N   Ready N   Inactive N`, every
  count over every row. The chosen tab is a lit chip, in the accent with
  the on-accent ink, as `/resume`'s chosen toolbar value is
  (`resume_view::chip`), and the others are dim. All four always show, so
  the row holds still as the counts move. Codex fills its chosen tab the
  same way. A terminal too narrow for the row keeps the chosen chip alone.
- **The list** has a label column sized from every row (a description cut
  with `…`), then the row's word, then an agent's runtime (`48s`, `1m 2s`).
  A filter that matches nothing says so in the list's place: `No working
  agents`, `No ready agents`, `No inactive agents`. `All` always lists
  `main`.
- **The detail** of the highlighted row hangs under the list. For an
  agent it has three parts. First, its type and counters
  (`general-purpose agent · 4 tool uses · 16.5k tokens`). Then, while it
  works, what it is doing, on one row in the roster tree's grammar
  (`AgentRun::activity_shown`, `docs/agents/agent-progress.md`); once it
  has settled, how it ended. A finished agent shows its answer's first
  line, cut to one row; a failed one its error, wrapped whole; a stopped
  one `Stopped by you` or `Stopped`. Last comes its task, the prompt it
  was launched with, cut to two rows as codex cuts its `Prompt`. For
  `main` the detail is the conversation's thread title when it has one.
- **The hint** is the ↓ manager's spoken dialect:
  `↑/↓ to select · Enter to view · x to stop · Tab to filter · Esc to close`.
  Its `x` clause says what the key does to the highlighted row: `x to
  stop` on a running agent, `x to clear` on a settled one, and nothing on
  `main`. On a tab that lists nothing it is `Tab to filter · Esc to
  close`. A narrow terminal drops whole clauses in this order: `Tab to
  filter`, `↑/↓ to select`, the `x` clause, then `Enter to view`, so the
  key that closes always stays.

The page has no text entry, so the cursor is hidden and seated on the `❯`
row (`layout::menu_marker_seat`).

## Keys

The page owns every key while it is open. Its keys are the menus' keys
(`docs/architecture/tui-design.md` *Keys*), plus the tabs and codex's →:

| key | does |
| --- | --- |
| ↑ / ↓ | move, wrapping at the ends; Home / End jump |
| Enter, → | open the highlighted row: an agent's session view (switching from another one), or `main` |
| x | stop the highlighted running agent; on a settled one, clear it (the roster's `x`, `Action::StopAgent`); on a retired one, clear it from the page |
| Tab / Shift+Tab | the next or previous tab |
| Esc, ←, Ctrl+C | close the page |
| Ctrl+O, Ctrl+D | the transcript and context overlays of the conversation on screen, as from an info page |

← closes the page as it opened it. That makes ← a toggle between the
composer and the page, and → the way into a row. Codex leaves ← inert in its
center. Ctrl+C closes rather than quits, the rule for every page here. In
codex it quits.

Opening a row closes the page. Enter on the agent already on screen closes
it and changes nothing else. A stop leaves the page open. On `All` the
highlight stays on the stopped row, which now reads `Stopped`, so the user
sees what they stopped; on `Working` the row leaves the tab and the next one
takes the highlight. A clear removes the row from the page, and if its view
was the one on screen, the main conversation comes back under the page
(`Session::stop_agent`).

## Opening it

- **←**, plain and unmodified, with the composer empty: no draft, no `/`,
  `@` or `$` band, not on a `!` line. It works in the main conversation and
  in an agent's view, mid-turn included, whenever there is an agent to list
  (`App::agents_page_available`). With no agent it stays the cursor key it
  always was. It does nothing visible on an empty composer, and a toast for
  every stray ← would be noise. Arriving from a lit shell indicator or the
  ↓ roster, ← first clears the highlight, as any key those claim
  (`docs/agents/agent-tool.md`).
- **`/agents`**, codex's command, from the palette. With no agent to list
  it opens nothing and raises the toast `No agents yet — ask the model to
  launch one`. The design guide's rule is never to open an empty page.
- **The hint `← for agents`**. Codex puts it in the composer's footer as
  `← for agents · ? for shortcuts`. This app keeps no passive hint row
  (`docs/input/shortcuts.md` *Known divergences*), so the hint rides the
  roster's `● main` row instead, pinned right. That row is there only while
  the roster lists an agent, so the hint costs no row. It shows only while
  ← would open the page: `App::agents_hint_shown` is the same predicate the
  key arm reads, so a draft or an open band takes it away, as codex's
  composer does. It is keyed: `←` in the accent beside its dim words.

Opening the page closes the `?`, `/`, `@` and `$` bands, the roster's
selection, the lit shell indicator and a primed Esc-Esc. That is every
page's open rule.

## Live

Nothing on the page is stored but the filter and the highlighted id, so it
follows the agents as they move. A row turns `Ready` when its agent
finishes, a new launch joins the list, and a swept row moves from the
roster's part of the list to the retired part. The running agents' runtimes
tick on the frames the roster already books (`ui::animation_frame_in`'s
`roster_tick_in`). The page books none of its own, so an idle screen with no
running agent stays still (`docs/performance/idle-cpu.md`).

## Short terminals

The page sheds before it would flow (`model_view::first_page_that_fits`).
The detail goes first, then the subtitle. Then the list becomes a window of
as many rows as fit between the `↑`/`↓` overflow slots, under the title
and the tabs. The last rung is the compact page, `/worktree`'s, with the
title in the search line's seat (`model_view::compact_page`). That rung fits
a terminal one row tall, so the page never has rows to flow. It is still
signed `FlowSign::Frozen` on its filter, because its runtimes tick between
keystrokes (`docs/architecture/view-flow.md`): if a rung ever overshot,
signing its rows would purge-rebuild the screen every second.

## Left out from codex

The rest of codex's center belongs to its sessions-across-backends model,
which one conversation per process doesn't have:

- the docked split beside the conversation, which needs codex's alternate-
  screen transcript
- the grouping by project, directory or model; one session has one of each
- search, paging and `Show more`, for a list of at most a few dozen rows
- new task, new worktree, fork, rename, pin, hide, archive and delete. A
  new agent is the model's to launch, and `/fork`, `/worktree` and
  `/archive` act on the conversation itself
- the `?` help page; the hint names every key the page takes
- age (`5m ago`); the runtime is the clock an agent here has

## Code

- `src/app/agents_page.rs`: the page's state (`AgentsPage`, `AgentsFilter`,
  `AgentsRowId`), the derived rows (`App::agents_rows`, `AgentsRow`), its
  keys, and the predicates ← and the hint share.
- `src/ui/agents_view.rs`: the page's builder, its height and its paint.
- `ui::agent_list_lines`: the roster row that carries the hint.
- `src/app/keys.rs`: the page's arm in the key router and the composer's
  ← arm. `src/app/commands.rs`: `/agents`. `App::background_hint_elapsed`
  keeps the Ctrl+B hint off a running cell while the page would swallow
  the key.
- `src/ui/live.rs`, `src/ui/layout.rs`, `src/ui/view_flow.rs`: the paint,
  the hidden cursor's seat and the flow arm. `src/tui/view.rs` and
  `src/tui/actions.rs`: the region's height and the paste the page
  swallows. The page reuses the roster's actions (`ViewAgent`,
  `LeaveAgentView`, `StopAgent`), so the loop needs no new arm.

## Testing

- `src/app/tests/agents_page.rs`: what opens the page and what doesn't,
  every key, the rows' order and groups, the retired agents, and the
  highlight following its agent across changes.
- `src/ui/tests/agents_view.rs`: the frame hugging its content, the title
  dress, the tabs and their chip, the columns, the detail, the hint per
  row, the empty filters, the shedding at every height, and the roster's
  hint.
- `scripts/smoke/phases/193-agentcenter.sh`: the real binary in tmux. It
  covers the roster's `← for agents`, ← opening the page over a background
  agent, the tabs, Enter into the agent's view and ← back out, `main`'s
  Enter returning to the conversation, and `/agents`' toast with no agent.
