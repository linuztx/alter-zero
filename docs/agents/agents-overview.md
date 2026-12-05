# The agents overview — `←` for agents

While subagents exist, the footer offers **`← for agents`**. **←** on an
empty composer opens the **agents overview**: a page in place of the composer
that lists every session running in this process (the main session first,
then each subagent in launch order) with what each one is doing right now.
**Enter** (or **→**) switches the screen to the highlighted session.
**Alt+←** / **Alt+→** on an empty composer step to the previous or next session
without opening the page. It is Codex's `← for agents` navigation, adapted to
the sessions alter-zero actually runs.

```
❯ call background agents for the weather

● 2 background agents launched (↓ to manage · ctrl+o to expand)
   ├ Fetch current weather and time in Warsaw
   └ Fetch current weather and time in Manila

──────────────────────────────────────────────────────────────────────────────────────
  Agents
  2 agents · 2 running

    ● main
      ⎿  Ready
  ❯ ◯ general-purpose  Fetch current weather and time in Warsaw 48s · ↓ 16.5k tokens
      ⎿  Bash: curl -s 'wttr.in/Warsaw?format=3'
    ◯ general-purpose  Fetch current weather and time in Manila 52s · ↓ 15.9k tokens
      ⎿  Agent: Manila is 31°C and humid this afternoon.

  Alt+← / Alt+→ step through these sessions from the composer.

  ↑/↓ to select · Enter to switch · x to stop · Esc to close
──────────────────────────────────────────────────────────────────────────────────────
```

## What Codex does, and what carries over

Codex's footer reads `← for agents · ? for shortcuts`. Its ← opens the **agent
command center**, which lists **root tasks**: whole conversations hosted by its
app-server daemon, each with its subagents folded in, grouped as *Needs you*,
*Working*, *Ready* and *Inactive*. It opens on the conversation on screen;
↑/↓ move, Enter or → open the highlighted task, ← does nothing and Esc goes
back (`codex-rs/tui/src/app/agents_overview_view.rs`). Its hint is shown whole
or dropped whole when the footer is narrow (`chat_composer/passive_hints.rs`).
Its individual subagents are reached another
way, with **⌥← / ⌥→** (and a `/subagents` picker), which step through the
primary thread and its subagents in the order they were first seen, wrapping
at both ends.

Behind both is one architecture (`codex-rs/tui/src/app/thread_routing.rs`,
`thread_events.rs`, `session_lifecycle.rs`):

- exactly **one thread is displayed**; every thread, displayed or not, keeps
  folding its events into its own store;
- only the displayed thread renders live;
- a **switch rebuilds** rather than edits: save the old thread's draft and
  queue, activate the target, purge the terminal, replay the target's store,
  restore its draft, go live;
- the navigation order is first-seen and stable, and a displayed subagent that
  closes falls back to the primary thread.

alter-zero runs **one root conversation per process**; what runs concurrently
in it is the main session and its subagents. So the overview lists *those*.
The architecture carries over unchanged, because alter-zero already has it:

| Codex | alter-zero |
| --- | --- |
| the displayed thread (`ThreadViews::selected`) | the session in view: `App::agent_view` (`None` = main) |
| a thread's `ThreadEventStore` | the main session's `App::history`, each agent's `AgentRun::history` (the agent channel folds into it whether or not it is on screen) |
| only the displayed thread's receiver is drained into the widget | only the session in view commits: `commits_allowed` defers the main turn's commits under an agent view, and `Session::viewing_agent` gates an agent's incremental ones |
| a switch purges and replays the target's store | `repaint_agent_view` / `repaint_conversation`: a purge rebuild from the target's transcript, its in-flight partial re-committed (invariant 3) |
| `select_agent_thread`, the one switch path | `App::switch_session`, the one switch seam (below) |
| first-seen navigation order | launch order: `App::session_targets` |
| per-thread draft and queue saved on a switch | nothing to save: every navigation key requires an empty composer, and queues are already per session (`AgentRun::queued` / `followups`) |
| a closed displayed subagent falls back to the primary | a cleared or swept viewed agent closes its view (`stop_agent`, `remove_agent`) |

## Approaches considered

1. **Several root sessions, as Codex's command center does.** A page of whole
   conversations the user starts, leaves running and switches between. It
   needs what alter-zero is built without: one `App` per conversation (or
   per-conversation history, turn, queue, prompts and rollout inside one),
   one backend turn per conversation, per-conversation permission prompts and
   recorders, and a loop routing all of them. That is a different program's
   shape, not a feature on this one. Rejected.
2. **Make the ↓ roster richer** and let ← enter it too. The roster is a
   one-line-per-agent list under the footer, kept short because it sits in the
   idle live region. Growing it to show each session's activity would grow
   every screen with agents on it. Rejected.
3. **A page over the sessions this process runs, behind one switch seam**
   (chosen). The overview is a composer-replacing page, so it costs no rows
   until it is opened, and it has room for each session's live activity. The
   ↓ roster stays exactly as it was: the overview is a second way in, not a
   replacement. Every user-driven switch (the page's Enter, Alt+←/→, the
   roster's Enter) goes through one pure function, so "which session is on
   screen" has a single owner.

## The session model (`src/app/agents_overview.rs`)

- **`SessionTarget`**: `Main` or `Agent(id)`. One conversation the inline screen
  can show.
- **`App::session_targets()`**: every session the user can switch to, derived
  per call: main first, then the visible roster (`App::visible_agents`) in
  launch order. The overview lists it, Alt+←/→ walk it, and its order is the
  roster's, so the three never disagree. A row the user cleared with a second
  `x` is not a target.
- **`App::session_in_view()`**: `Main`, or `Agent(id)` while that agent's
  session view is open. Derived from `agent_view`, never stored twice.
- **`App::switch_session(target) -> Action`**: the one switch seam. To an agent:
  `open_agent_view` (which also makes it the roster's remembered pick) and
  `Action::ViewAgent(id)`. To main: close the view and `Action::LeaveAgentView`.
  To the session already in view, or to an agent no longer listed:
  `Action::None`. The boundary already answers both actions with a purge
  rebuild (`tui::agent::Session::enter_agent_view` / `leave_agent_view`), so a
  switch from one agent straight to another resets the one shared
  `agent_render` and rebuilds the new agent's transcript.
- **`App::cycle_session(delta) -> Action`**: Alt+←/→. One `wrap_step` over
  `session_targets()` from the session in view, then `switch_session`. With one
  agent it toggles between main and that agent.
- **`App::agents_navigable()`**: the gate every way in shares: at least one
  visible agent, an empty composer, not in shell mode, no palette and no file
  picker open. It used to be the roster's private `agent_selectable`; ↓ into
  the roster, ← into the overview, Alt+←/→ and the footer hint now ask the
  same question.

## Keys

| Where | Key | What it does |
| --- | --- | --- |
| composer, empty, agents listed | **←** | open the overview |
| composer, empty, agents listed | **Alt+←** / **Alt+→** | switch to the previous / next session, wrapping |
| composer, empty, agents listed | **Alt+B** / **Alt+F** | the same, for terminals that send Option+←/→ that way (macOS Terminal) |
| the overview | **↑** / **↓** | move, wrapping at the ends |
| the overview | **Home** / **End** | jump to the first / last session |
| the overview | **Enter** or **→** | switch to the highlighted session and close the page; on the session already in view, just close |
| the overview | **x** | stop the highlighted agent; on one that has settled, clear its row |
| the overview | **Esc** or **Ctrl+C** | close, staying where you are |
| the overview | **←** | nothing |

- ← with a draft keeps moving the cursor, and Alt+←/→ with a draft keep moving
  by word: every way in needs an empty composer, which is also why a switch
  never has a draft to carry (Codex saves one per thread; here there is none
  to save).
- **Ctrl+←/→** never switch. They stay word motion, as in Codex, which binds
  only Alt.
- ← does nothing inside the page. The loop forwards key presses only
  (`tui::actions`), and `term::InlineViewport::init` asks the terminal for no
  repeat or release reports (it pushes `DISAMBIGUATE_ESCAPE_CODES` alone), so
  a held ← is a run of presses: the first opens the page and the rest must
  not close it again, or holding the key would flicker it.
- The page owns every key while open, routed in `App::on_key` right after the
  ↓ shell manager. A paste is swallowed (`tui::actions`), as on every page
  without a field.
- **Esc** inside an agent's session view still returns to main, and the roster
  keeps its own keys (`docs/agents/agent-tool.md`).
- The page opens on the **session in view**: the `❯` starts on the row with
  the filled `●`, as Codex's command center opens on the conversation on
  screen. The ↓ roster keeps its own rule, its remembered pick
  (`docs/agents/agent-tool.md`); moving the page's `❯` changes nothing until
  Enter switches.

## The page (`src/ui/agents_overview_view.rs`)

The `/export` frame: rules, the title, blocks joined by single blank rows
(`docs/architecture/view-flow.md` *The frame hugs its content*):

- **Title** `Agents`, then a dim count: `2 agents · 1 running`, the running
  clause left off once every agent has settled.
- **One entry per session, two rows each.** The first row is the footer
  roster's own row (`ui::agent::roster_session_row`, which the roster draws
  with too), so the two lists can never disagree: the `❯` marker on the
  selection, the filled `●` on the session in view and `◯` on the others,
  then `main` or `{type}  {description} {elapsed} · ↓ {tokens} tokens`, the
  description cut with `…` so the counters stay whole. A settled agent's
  bullet turns green for `Done` and red for `Failed` / `Interrupted`. The
  second row is the live tree's `⎿` row (`ui::agent::agent_activity_row`),
  saying what that session is doing:
  - main: `Working…` while its turn is active (the word an agent's own row
    uses for the same state, and Codex's), else `Ready` (Codex's word for an
    idle conversation);
  - an agent: what its tree row says (`AgentRun::activity_shown`: its newest
    `Bash: …` call or `Agent: …` update, `Initializing…` before its first
    event, the status label once it settles), dim, or red once it failed or
    was stopped (`agent_status_color`), as in the tree.
- **At most `AGENTS_OVERVIEW_MAX_SESSIONS` (6) entries**, windowed around the
  selection with `ui::menu_window`. The count line says how many there are.
- **A dim line naming Alt+← / Alt+→**, the one place the cycling keys are
  taught on screen (the `?` band does not list them, below).
- **The hint follows the selection**, like the roster's:
  `↑/↓ to select · Enter to switch · Esc to close` on main,
  `… · x to stop · …` on a running agent, `… · x to clear · …` on a settled one.

It replaces the composer and only the composer: the streaming strip stays
above it, so opening it mid-turn hides nothing that is running (the ↓ manager's
rule). The band, footer and roster rows below the box are not drawn while it
is open. It has no text entry, so the cursor hides, seated on its `❯`
(`menu_marker_seat`).

**A short terminal sheds rows before the page would flow**
(`docs/architecture/view-flow.md` *A page that sheds rows before it flows*).
The page is built at five rungs (`RUNGS`) and the first that fits is drawn:
what a switch does not need yields first, so the Alt+←/→ line goes, then
every entry's activity row, then every entry but the selection, then the title
and its count. The selection and the hint stay on every rung:

| Rows (three sessions) | What the page keeps |
| --- | --- |
| 15 | everything |
| 13 | the Alt+←/→ line goes |
| 10 | each session folds to its first row |
| 8 | only the selected session |
| 5 | the title and the count go: rule, selection, hint, rule |

Only a terminal shorter than the last rung flows the page's top into
scrollback, and the roster rows there tick with every agent's clock and
tokens. So the page signs its flow on what it *is*, the selection and the
sessions it lists, never on its rows (`FlowSign::Frozen`, as the `/mascot`
picker does): a tick leaves the flowed top as it is, and a move or a launch
re-flows it.

## The footer hint

While `App::agents_navigable()` holds, the footer line ends with
` · ← for agents`, the arrow in the shortcuts' key colour and the words in the
footer's dim. It is the last segment, so it is the first to go on a narrow
terminal, and it goes **whole**: a chain that cannot fit it drops the hint
before the ellipsis cuts anything else, and the hint itself is never cut. It
leaves while the composer holds a draft (← moves the cursor then), in shell
mode, and once the last agent leaves the roster. Codex shows its hint with no
agents at all, because its command center also starts and resumes tasks; here
the page has nothing to offer without agents, so neither the hint nor ← appears
until there are some, which also leaves every agent-free footer unchanged.

The `?` band does not list ← or Alt+←/→. Its 18 entries fill exactly three rows
of six columns at the widths `docs/input/shortcuts.md` pins, and the roster's ↓
was never listed there either: the agent keys are taught where they apply, by
this hint, by the page's own lines and by the launch cell's `↓ to manage`.

## Lifecycle

- **Closes with the last agent.** When a sweep or a clear leaves no visible
  agent, the page closes and the composer returns: there is nothing left to
  switch to.
- **The selection follows its session.** The page holds a `SessionTarget`, not
  an index, so a roster that grows or shrinks underneath keeps the `❯` on the
  same session. When the highlighted agent itself leaves (an `x` clear, a
  sweep), the `❯` moves to the session that took its place, or the one before
  it at the end of the list.
- **`/clear`** closes it with everything else the roster owned.
- **Background work keeps running.** Nothing stops because the page is open: an
  agent's events keep folding into its transcript and its row keeps updating,
  the main turn keeps committing above the page while main is in view, and the
  Ctrl+B background hint is suppressed while the page covers the running cell
  (`App::background_hint_elapsed`), as on every page.

## Tests

- `src/app/tests/agents_overview.rs`: the gate, opening on the session in view,
  the page's keys, `switch_session` and `cycle_session` (wrapping, main
  included, the macOS Alt+B/Alt+F spelling, Ctrl+arrows never switching), the
  selection following its session, closing with the last agent and on `/clear`.
- `src/ui/tests/agents_overview_view.rs`: the page's rows, marks and colours,
  the roster's row with its counters (the description cut to keep them whole)
  over the live tree's `⎿` row, the hint per selection, windowing, width, the
  frame hugging its content, the height, the shedding ladder, the flow below
  its last rung and its sign (a tick keeps it, a move re-flows it), the cursor
  seat, and the page in the live region under the strip; the footer hint in
  `src/ui/tests/footer.rs`.
- Smoke phase `179-agentsoverview.sh`: the hint on screen with background
  agents running, ← opening the page, Enter switching into an agent (a purge
  rebuild from its own transcript), Alt+→ stepping to the next agent and
  wrapping back to main, Alt+B stepping backwards, ← reopening the page on the
  session in view, a paste swallowed, and Esc closing the page.
