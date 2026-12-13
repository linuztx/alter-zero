# The agent command center — `←` for agents

The command center is one page that lists the conversation on screen and
every agent it started — the ones running, the ones that just finished, and
the earlier ones the footer roster has let go — then every other
conversation of this directory, live or saved, and switches the screen to
any of them, whether or not the one on screen is working. It is a port of
codex's command center (`/agents`, `←` on an empty composer), sized to what
Alter Zero holds: the conversations live in this process and their
subagents, and this directory's saved conversations, where codex lists every
task on the machine (*Differences from codex*). How several conversations
stay live at once, and what leaving one does, is
`docs/sessions/live-conversations.md`.

Before it, the footer roster (`docs/agents/agent-tool.md` *The roster*) was
the only way into an agent's session, and only while its row lingered there:
thirty seconds after an agent finished, its row was swept and its session
could no longer be opened, though `App` kept its whole transcript for the
lead's resume.

## Opening it

- **`←` on an empty composer** (`App::agent_center_openable`): a plain `←`
  with nothing typed, outside shell mode, with no `/` palette, `@` or `$`
  band open, and at least one agent the page would list or another live
  conversation (`App::has_center_rows`). Inside an agent's session view too,
  where the composer is that agent's. Saved conversations alone don't open
  it: `/resume` is the way to those. Without anything to list `←` keeps its
  old meaning, which on an empty composer is nothing.
- **`←` in the roster selection** (↓ then `←`) opens it on the row the `❯`
  was on.
- **`/agents`**, `Open the agent command center`, lists right after
  `/worktree`; `/a` and Enter still reach `/archive`, which lists first.
  With no agent and no other live conversation to list it answers with the
  info toast `No agents in this conversation` and opens nothing.
- **The hint**: while `←` would open the page, the roster's `● main` row
  carries `← for agents` pinned to its right in the keyed dialect (the key
  in the accent, its words dim). It is dropped whole when the row is too
  narrow for it, and it is absent whenever `←` would do something else.

It opens on the session in view — `main`, or the agent whose session view
is open — under the **All** tab, and asks a worker for this directory's
saved conversations (`App::next_saved_round`); the list from the last
opening shows until the answer comes, and the rows it brings join the page
then, so the page can grow a moment after it opens.

## The page (src/app/agent_center.rs, src/ui/agent_center_view.rs)

```
────────────────────────────────────────────────────────────────────────────
  Agent command center
  This conversation, its agents and the others here. Enter switches to one.

   All (7)    Needs you (1)    Working (2)    Ready (2)    Inactive (2)

  ❯ ● main             Fix the wrap bug                     Working      1m 5s
    ◯ general-purpose  Weather in Paris                     Done           12s
    ◯ Explore          Find where the roster is drawn       Failed          3s

    ◯ conversation     Port the toast table                 Needs input   4m 2s
    ◯ conversation     Refactor the tests                   Working         9s
    ◯ conversation     Add the changelog entry              Ready
    ◯ conversation     Split the event loop                 Inactive    3h ago

    Read: ~/src/alter-zero/src/ui/agent.rs

  ↑/↓ to select · Enter to view · Tab to filter · Esc to close
────────────────────────────────────────────────────────────────────────────
```

A **menu** (`docs/architecture/tui-design.md` *The families*): no search
line, the `❯` on the highlighted row, the hardware cursor hidden with its
seat on that row. Its blocks — the header, the tab strip, this
conversation's rows, the other conversations' rows, the highlighted row's
details, the hint — are joined by one blank row between the family's rules,
so the page's height is its line count; a tab with rows in only one of the
two blocks shows only that one. It is built from
the ↓ manager's list (`background_view`: running things to view and stop),
`/worktree`'s frame and shedding, and `/plugins`' tab strip.

### Rows

One row per session, in two blocks. This conversation's: `main`, then the
roster's agents in launch order (the rows ↓ walks), then the agents the
roster has let go, newest first; a row the user cleared with `x` is not
listed. Then the other conversations': the live ones, those waiting for the
user first, then the working, then the ready (each group in the order the
boundary hands them over), then this directory's ten newest saved ones.

| column | main | an agent | another live conversation | a saved conversation |
| --- | --- | --- | --- | --- |
| bullet | `●` while it is the session in view, else `◯` | the same; green once done, red once failed or stopped | `◯`, amber while it needs the user | `◯` |
| kind | `main` | its type (`general-purpose`), `…`-cut past 20 columns | `conversation` | `conversation` |
| title | the thread's title, else its first message | its description | the same as main's, for that conversation | the same, from its rollout |
| status | `Working` while a turn runs, else `Ready` | `Working` until it settles, then `Done`, `Failed` or `Stopped` | `Needs input`, `Working` or `Ready` | `Inactive` |
| time | how long the turn has run | how long it ran (live until it settles) | how long its turn has run | how long ago it was written (`3h ago`, `/resume`'s words) |

A live conversation's agents and shells fold into its status: it is
`Working` while any of them runs, and you see them once you switch to it.

The kind column is as wide as the widest kind of any row, listed or not;
the status column as wide as the widest word any listed row could come to
show (`Needs input` only beside another live conversation, `Inactive` only
beside a saved one); the time column fits `59m 59s` and `99d ago`, and
widens for every row when one reads wider. So no column moves while a row
changes state or a tab changes. A row too narrow sheds the kind, then the
time, then the status, before its title. Every column but the title is dim;
the highlighted row's kind and title wear the accent, the title bold. An
inactive row's title is dim.

A settled agent whose Tab follow-up is still waiting reads `Working`: it is
about to run again (herdr's busy rule).

### Tabs

`All`, `Needs you`, `Working`, `Ready` and `Inactive`, codex's five, as a
strip of chips (the `/plugins` page's: the current chip lit, `‹`/`›` when
the strip is too wide), each with its count. Tab and Shift+Tab move along
it, wrapping. A row's tab says **where** it is; its status word says **how**
it is:

- **Needs you**: another live conversation whose permission prompt or
  question waits for the user. This conversation's own never does: its
  prompt is a modal over every page.
- **Working**: main while a turn runs; an agent whose run is under way;
  another conversation while its turn, an agent or a shell of it runs.
- **Ready**: main when idle; an agent that settled and is still on the
  roster; another conversation with nothing of it running.
- **Inactive**: an agent the roster swept after its linger
  (`AGENT_LINGER`), kept with its transcript for the lead's resume
  (`docs/agents/agent-tools.md` *Retention*): up to the newest 16; and this
  directory's saved conversations.

A tab with nothing in it shows a dim `No sessions need you`, `No working
sessions`, `No ready sessions` or `No inactive sessions` in the rows' place:
its rows are main, agents and conversations alike.

### Details

Under the list, dim, for the highlighted row:

- **main**: what it said last — the first line of the newest reply on the
  main conversation, whichever session is in view — wrapped to at most two
  rows, `…`-cut. Its row already names it (the title, else the first
  message), so the details never repeat that; before main has replied there
  are none.
- **an agent**: what it is doing while it runs — the roster tree's activity
  row (`Read: ~/src/x.rs`, `Agent: {what it said}`) — or how it ended: the
  first line of its answer, its error, `Stopped before it finished`; at most
  two rows. Then its facts: `Agent {id} · {n} tool uses · {tokens} tokens`,
  a count left out while it is 0. The id is the one the lead and the Ctrl+O
  cell know it by; it is named as an agent so a row with nothing counted yet
  never reads as a stray word.
- **another live conversation**: what the boundary says it is doing — what
  waits for the user, what it is running, or what it said last — at most two
  rows.
- **a saved conversation**: nothing; its row says what it is and how old.

A reply's or an answer's first line is read **as it renders**: that line goes
through the transcript's own markdown renderer and its text is read back, so
`**`, `` ` `` and `#` style it and never show (`rendered_opening`). Only that
line is rendered, however long the reply, so the page costs one line's render
a frame.

## Keys

The page owns every key (`App::on_key_agent_center`):

| key | does |
| --- | --- |
| ↑/↓, Home/End | move, wrapping at the ends; jump |
| Tab, Shift+Tab | the next, previous tab |
| Enter | switch the screen to the highlighted session and close the page: `main` leaves an open agent view; an agent opens its session view; an inactive agent comes back to the roster first (below); another live conversation is switched to, and a saved one opened, beside this one (`docs/sessions/live-conversations.md`); the session already in view just closes |
| `x` | an agent still running: stop it (the roster's first `x`); a settled one: clear it, which takes it off the page and the roster; an inactive one: clear it from the page. Another conversation whose turn runs, working or waiting on the user: stop the turn, its agents and shells running on (Esc's stop); any other: close it, its agents and shells stopped, leaving it saved — stopping only those would post their endings, which start a turn of their own. On `main` and a saved conversation nothing: main's turn stops with Esc in the conversation, as always |
| Esc, Ctrl+C | close |

`←` and `→` do nothing, so the auto-repeat of the `←` that opened the page
acts on nothing in it. The hint is spoken, `↑/↓ to select · Enter to view ·
x to stop · Tab to filter · Esc to close`, with `x to clear` on a settled
agent and no `x` on `main`; on another conversation `Enter to switch`, with
`x to stop` while its turn runs and `x to close` otherwise (the key arm's
own predicate, `AgentCenterRow::stoppable`); on a saved one `Enter to open`
and no `x`. A narrow terminal drops `Tab to filter`,
then `↑/↓ to select`, then the `x` clause, then the Enter clause, and always
keeps `Esc to close`.

The selection is kept **by id**: rows that come, go or change tab under it
leave it where it is. When its row leaves the tab — swept, cleared, or
settled out of **Working** — it falls to the row that took its place, else
the last row; a new tab without it starts on its first row.

### Reopening an inactive agent

Enter on an inactive agent moves it back onto the roster
(`App::revive_agent`), status and transcript as they were, and opens its
session view. It is a settled agent again: a message typed there starts a
continuation run, as on any settled agent, and once the view is left its row
lingers and is swept again. The registry keeps a settled agent's
conversation for as many agents as `App` keeps rows, so the continuation
finds it.

## Short and narrow terminals

The page sheds before it would flow (`model_view::first_page_that_fits`),
`/worktree`'s ladder: the whole page; without the details; the title, the
strip and a window of the rows riding the highlight between `↑`/`↓` slots;
then the compact ladder with the title in the search line's seat
(`model_view::compact_page`); the shed pages list the two blocks without the
blank between them. What it shows moves with the clock — runtimes, an
agent's activity, another conversation's turn, whose elapsed the boundary
refreshes before each draw and whose next second the page books
(`ui::animation_frame_in`) — so a page that still flows signs its flow
`FlowSign::Frozen`, as the ↓ manager does.

## Differences from codex

- **Rows are this directory's conversations**, not every task on disk:
  codex lists one row per task across projects, with search and paging;
  here the saved ones stop at the ten newest, and `/resume` lists the rest.
  A live conversation's agents fold into its status instead of listing
  under it.
- **`Needs you` holds only other conversations.** The conversation on
  screen shows its own prompt as a modal over every page, so its rows never
  wait there.
- **The status says how an agent ended** (`Done`, `Failed`, `Stopped`),
  where codex's task, a conversation, is only ever `Ready` again; the tab
  keeps codex's grouping.
- **Keys**: no new task (`n`), worktree (`w`), resume (`o`), fork (`f`),
  rename (`r`), archive (`a`), delete, hide, pin, search or grouping, and no
  help page; `x` stops an agent, not the main turn.
- **One frame**: it replaces the composer as every page does, rather than
  taking the whole terminal; details go under the list, not in a pane beside
  it.
