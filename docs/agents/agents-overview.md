# The ← agents overview switches the screen between sessions

Date: 2026-12-05

## The request

> implement a new "← for agents" TUI and architecture design for alter-zero
> that allows to switch running session … make it like codexcli architecture

Before this page the only way onto another conversation was the footer
roster: ↓ into it, ↓ again to the agent's row, Enter. It works, but nothing on
screen says it is there, and walking several agents means leaving and
re-entering the roster each time.

## What codex does

Codex (`codex-rs/tui`) has three pieces, and the third is the one worth
copying whole:

- **The footer hint.** On an empty composer the footer leads with
  `← for agents`, and plain ← opens the **agent command center**: a dashboard
  of root tasks across projects and backends, each with a status dot
  (`Needs input`, `Working`, `Ready`, `Inactive`) and a details panel. ↑/↓
  walk it, Enter or → open the highlighted task, Esc goes back unchanged.
- **⌥← / ⌥→.** With an empty composer and nothing else open they step
  straight to the previous or next thread of this session — main and each
  subagent, in first-seen order, wrapping. macOS terminals without enhanced
  key reporting send Option+arrows as the readline word keys, so ⌥b / ⌥f do
  the same there.
- **The architecture.** Every thread keeps its own event store and runs
  whether or not it is on screen. The chat view is disposable: a switch
  throws it away and replays the target's store into a fresh one. Which
  thread comes next is a pure navigation state, append-only in first-seen
  order, and traversal always starts from the thread **displayed**, never
  from a cursor somewhere else.

## How alter-zero maps it

| codex | alter-zero |
| --- | --- |
| a thread | a **session**: `SessionRef::Main`, the lead (`App::history`), or `SessionRef::Agent(id)`, a roster `AgentRun` (its own `history`) |
| the per-thread event store | each session's own transcript; subagents run in-process and keep running off screen |
| replay into a fresh chat view | the purge rebuild (`term::reflow`, invariant 3) the agent session view already does: `Action::ViewAgent` / `Action::LeaveAgentView` |
| `AgentNavigationState` | `App::sessions()` (the order) and `App::viewed_session()` (where a step starts) |
| the command center | the overview page, listing this process's sessions |
| ⌥← / ⌥→, ⌥b / ⌥f | Alt+← / Alt+→, Alt+b / Alt+f |

Alter-zero runs **one lead per process**: there are no other root tasks to
list (past sessions are `/resume`'s, `docs/sessions/resume.md`). So the
command center folds onto what codex's `/subagents` picker lists — `main`
and each agent — which is exactly what "switch the running session" means
here.

## One switch

`App::switch_session(target)` is the only code that changes which
conversation is on screen, and every door goes through it: the overview's
Enter and →, the footer roster's Enter, and Alt+←/→. It returns:

- `Action::None` when `target` is already on screen, or is an agent the
  roster no longer lists;
- `Action::LeaveAgentView` for `main`, after `close_agent_view`;
- `Action::ViewAgent(id)` for an agent, after `open_agent_view` (which also
  records the roster's pick, so ↓ afterwards lands on that agent,
  `docs/agents/agent-tool.md`).

The boundary's handling of those two actions is unchanged: repaint from the
target's transcript in one synchronized frame. Before this page the roster's
Enter built the same two actions by hand; three doors each doing it would
have been three chances to disagree.

## Order, and where a step starts

`App::sessions()` is `main`, then every agent the roster lists, in launch
order — codex's first-seen order. It is derived from the roster on every
call, never kept beside it, so the two cannot drift. A row the user cleared
(`x` on a settled agent) is no session, and an agent swept after its linger
leaves the order with its row. That is a deliberate difference from codex,
which keeps a closed thread's slot: here the order is the roster, and the
roster sweeps.

`App::viewed_session()` is the conversation on screen. Alt+←/→ step from it,
and the overview opens with it highlighted — never from the roster's
selection memory or the page's last highlight, which would step from
somewhere the user is not looking. `App::adjacent_session` wraps at both
ends and answers `None` with fewer than two sessions.

## The page

`App::agents_overview: Option<AgentsOverview>` holds the open page: the
highlighted session **by identity**, plus the row it last sat on.

**Opening.** ← on an idle composer — `App::agent_selectable`: empty, not in
shell mode, no palette or `@` picker — with at least one agent listed. With
nothing to switch to, or with a draft, ← keeps its cursor meaning. Opening
dismisses what shared the composer's keys: the `?` band, a primed backtrack,
the lit shell indicator and the roster selection.

**Keys.** The page owns every key while open, like the ↓ shell manager
(`docs/tools/background.md`); `on_key` routes it right after that band.

| Key | Effect |
| --- | --- |
| ↑ / ↓ | move the highlight, wrapping at both ends |
| Enter, → | switch to the highlighted session and close the page; on the session already on screen, just close |
| x | stop the highlighted agent, or clear it once it has settled (the roster's own `x`); nothing on `main` |
| Esc, ←, Ctrl+C | close without switching |
| anything else | ignored: nothing reaches the composer underneath |

A paste is swallowed at the boundary (`tui::actions`) for the same reason.
Ctrl+B does nothing while the page is open, so `App::background_hint_elapsed`
answers `None` and the running cell above the page stops advertising it.

**When the roster changes underneath.** `remove_agent` (the sweep) and the
clearing `x` call `reseat_agents_overview`: the highlight stays on its
session while that is still listed, and moves to the row that took its place
when it is not. With no agent left the page closes, because a switcher over
`main` alone has nothing to switch to (the ↓ manager's rule for its last
shell). A launch only appends, so it never moves the highlight, and ↑/↓
step from where the highlighted session sits now.

## What it looks like

```
──────────────────────────────────────────────────────────────────────────
  Agents
  2 agents · 2 running

  ❯ ● main
      ⎿  Idle
    ◯ general-purpose  Fetch current weather and time in Warsaw 12s
      ⎿  Bash: Fetching Warsaw weather
    ◯ general-purpose  Fetch current weather and time in Manila 3s
      ⎿  Initializing…

  ↑/↓ to select · Enter to view · Esc to close
──────────────────────────────────────────────────────────────────────────
```

- The title, then the roster's counts: `{n} agents`, and `· {k} running`
  while any has not settled.
- Each session's name row is **the footer roster's row**,
  `ui::agent::roster_session_row`, which both now share: the `❯` and the
  accent mark the highlight, the filled `●` and bright bold text the session
  on screen, an agent's bullet turns green or red for a finished run's
  linger, and its `{elapsed} · ↓ {tokens} tokens` suffix always fits.
- Under it a `⎿` row says what the session is doing: the lead's `Working…`
  while its turn runs and `Idle` after, an agent's live activity
  (`AgentRun::activity_shown`, the tree row's text) or how it settled, red
  for a failure or a stop.
- The key hints name what `x` does on the highlighted row: nothing on
  `main`, `x to stop` on a running agent, `x to clear` on a settled one.

## Geometry

The page is a composer-replacing page like the ↓ band
(`docs/architecture/view-flow.md`). It replaces the composer, the footer and
the roster under it, and the streaming strip keeps its rows above, so the
lead's running turn stays in sight while the user picks
(`ui::agents_overview_height`, `ui::live`'s `view_split`). The frame hugs its
content.

It lists at most `AGENTS_OVERVIEW_MAX_SESSIONS` sessions at once, windowed
round the highlight (`menu_window`), and fewer on a short terminal:
`sessions_that_fit` keeps the page within the terminal's height. That count
only grows with the height, which is what keeps the height and the paint in
agreement: the region is sized from the page built at the terminal's
height, the paint rebuilds it at the region's, and both builds pick the same
window.

Below one session's room the page flows its top into scrollback. Its rows
tick — every agent's elapsed, tokens and activity move at the 32 ms cadence
the roster keeps running — so the flow is signed `FlowSign::Frozen` on the
highlighted session and the session list, never on the rows. A tick never
purge-rebuilds the screen; a highlight move, a launch or a sweep re-flows
it. No text entry, so no caret (`ui::cursor_visible`).

## The footer offers it

The footer chain ends with `· ← for agents` — the key in the shortcuts' key
colour, the label dim — exactly while ← would open the page
(`App::agents_hint_visible`: the page closed and `agent_selectable`). It is
the last segment, so a narrow footer's ellipsis takes it before the model,
the path or the gauge (`docs/screen/footer.md`).

## Where alter-zero differs from codex, and why

- **Sessions, not tasks.** One lead per process, so the page lists this
  process's sessions rather than root tasks across projects.
- **The hint needs an agent.** Codex offers ← even with one thread. Here an
  empty roster leaves ← as the cursor key, and the footer says nothing.
- **← closes the page.** Codex ignores ← inside its command center. Here →
  goes into the highlighted session and ← backs out, like the ↓ band's
  details page.
- **Ctrl+C closes the page** instead of quitting: every alter-zero page's
  rule.
- **No approvals queue for off-screen sessions.** A permission prompt here is
  a global modal that owns every key, its title saying which agent type
  asked (`docs/tools/permissions.md`), so nothing waits unseen in a session
  that is not on screen.
- **Settled agents leave the order** after their linger, with their roster
  row.
- **No `/agents` command and no `?` band entry yet.** The footer offers ←
  whenever it works, and `/agents` is the name Claude Code gives to managing
  agent definitions, which alter-zero may want for that.

## Tests

- `src/app/tests/agents_overview.rs`: the order, the session in view, every
  key, the switch's results, Alt+←/→ and Alt+b/f with and without a draft,
  the highlight across roster changes, the close on the last agent, the
  footer gate and the Ctrl+B hint gate.
- `src/ui/tests/agents_overview_view.rs`: the page's rows, marks, hints,
  window, height, paint over the strip, the footer hint and the frozen flow.
- Smoke phase 179 (`scripts/smoke/phases/179-agentsoverview.sh`) drives it in
  the real binary: open, a swallowed paste, switch in, Alt+→ twice through
  the wrap, Alt+← back, ← inside an agent's view, Enter on `main`, Esc.

## Code

`src/app/agents_overview.rs` (sessions, the switch, the page's keys),
`src/app/keys.rs` (routing, ←, Alt+←/→), `src/app/agent.rs` (the roster's
Enter, the reseat calls), `src/app/status.rs` (the Ctrl+B hint gate),
`src/ui/agents_overview_view.rs` (the page), `src/ui/agent.rs`
(`roster_session_row`), `src/ui/footer.rs`, `src/ui/layout.rs`,
`src/ui/live.rs`, `src/ui/view_flow.rs`, `src/tui/view.rs`,
`src/tui/actions.rs`.
