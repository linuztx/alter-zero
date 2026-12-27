# MCP tasks — work a server goes on with

Some of what a server does takes minutes: a render, a build, a report over a
large database. Such a server can answer a tool call with a **task** instead of a
result: a handle to ask after until the work is done. The call stays with the
turn if the work is quick. If it isn't, the turn goes on without it, and its
result comes when it is there.

The protocol calls it the tasks extension (`io.modelcontextprotocol/tasks`,
2026-07-28). It is the server that decides, call by call: there is nothing for the
user or the model to ask for, and nothing to turn on.

```
❯ Render the intro in 4K

● Studio - render (MCP)(scene: "intro", quality: "4k")
  ⎿  Running in the background (↓ to manage)

● The render is under way. I'll tell you when it is done; meanwhile, what
  should the title say?

✻ Hatched for 14s · 7:44 PM · 1 MCP task still running
```

and a minute later, of itself:

```
● MCP task "studio - render" completed

● The intro is rendered: out/intro-4k.mp4, 1.2 GB.
```

## The first ten seconds

A task's call waits for it, as for any other call. What the server says it is doing
stands under the running call, and Ctrl+O opens it:

```
  Calling Studio… (ctrl+o to expand)
  ⎿  Studio - render(scene: "intro") (6s · Pass 1 of 8…)
```

**A task that ends within ten seconds is just a slow call.** Its result is the
call's, and nothing of the rest of this page is seen.

**One that takes longer goes on in the background** (`Patience::hand_over`). The
model reads that it does, under which id, what the server last said, and that it
is notified, so it shouldn't make the call again. The turn goes on.

**A round is held up once.** The calls of one round are made one after the other
(`docs/tools/parallel-tools.md`). Once one of them has gone to the background,
those after it go there at once (`McpCaller::left_one`): five renders hold the
turn up for ten seconds, not for fifty. The next round starts afresh.

The time stands still while the user is asked something on the task's behalf
(*A question on the way*), so nobody finds a task gone to the background because
they read its question.

Two callers have no later turn to be told in, so they wait for as long as it
takes: a subagent (`docs/agents/subagents.md`), and a run with nobody there
(`docs/cli/headless.md`).

**Esc while the call waits stops the task too.** Its server is told
(`tasks/cancel`). Once it is in the background, stopping the turn leaves it alone,
as it does a background shell.

## In the background

It is in the list the background shells are in (`docs/tools/background.md`), which
is called after what is in it: `Background shells`, `MCP tasks`, or `Shells and MCP
tasks`.

```
  MCP tasks
  2 running

  ❯ studio - render   1m 11s
    studio - render   52s

    Earlier in this session (0)

    MCP task · scene: "intro" · started by the main agent

  ↑/↓ to navigate · Enter to view · x to stop · Esc to close
```

- **↓ from the composer** leads to it from the footer's `· 2 MCP tasks`, Enter
  shows it with what the server says it is doing, `x` stops it.
- **What its call was given** tells it from another of the same tool. It is
  read off the call's cell (`App::mcp_task_arguments`) and kept nowhere else: by
  the time the call reaches the server a secret's placeholder has been filled in
  (`docs/slash-commands/secrets.md`), and in the cell it has not.
- **What the server says of it** is its output, a line each time it says something
  new, and under them what the call came to. A server keeps no other log of a task.
  One of the user's secrets that it repeats is named there, not shown, as in any
  call's result (`docs/slash-commands/secrets.md`).
- **`✻ … · 1 MCP task still running`** ends a turn that leaves one behind.
- **When it ends** a notice says how, green or red, and its result goes to the
  model as the next thing it reads, in a turn of its own if none is running. It is
  the result the call would have had, with its pictures, under the id the model
  was given for the task.

| how it ended | the notice |
| --- | --- |
| it has a result | `MCP task "studio - render" completed` |
| its result is an error, or it broke off | `… failed` |
| the user, the model or its own server stopped it | `… was stopped` |
| nobody can say | `… has an unknown outcome` |

**The model has two tools for it**, offered while a connected server says that it
keeps tasks, or there is one to look after. They are `agentoutput` and
`agentkill` for a server's work, in their words:

- **`mcptaskoutput`** says how a task stands, and has its result once it is over.
  With `wait` it waits for the end, up to 600 seconds, and shows the server's
  words meanwhile. Ctrl+B ends the wait, not the task.
- **`mcptaskkill`** stops one. What it has done already stays done, and the tool
  says so.

Neither asks for permission. The call that began the task did.

A result is told once: read with `mcptaskoutput`, it isn't announced again, and
the other way about.

## A question on the way

A task can wait for the user as a call can (`docs/extensions/mcp-elicitation.md`),
in the background as well. The question takes the composer's place when it comes,
with the same title and the same keys, and the task goes on with the answer
(`tasks/update`).

- **Each question is put once**, however often the server lists it, and at most
  sixteen of one task (`MAX_QUESTIONS`).
- **One the task no longer waits for** leaves the screen.
- **An answer that doesn't get through** is sent until it does. One the server
  *refuses* three times ends the task here, with its reason: without it the
  server would wait for good.
- **What was asked, and how it went,** is under the call's cell if the call still
  waited, and with the result the model reads if it didn't.

## Asking after it

The app asks (`tasks/get`) at the pace the server names (`pollIntervalMs`), kept
between a quarter of a second and thirty, and every two seconds if it names none.
The extension has a way to be told as well, over the change stream
(`notifications/tasks`). This app doesn't use it: a host must be able to ask
anyway, and a server that keeps tasks is seldom one that keeps a stream open.

**A server that can't be reached** isn't a task that failed. The connection may
be made again, by the app or by the user from `/mcp`, and the task is asked after
over the new one. What ends it is time:

- **Five minutes** without a word from the server (`Patience::silence`).
- **Thirty seconds** of a server that answers, and says it has no such task
  (`Patience::unknown`). One that keeps tasks in several places can take a moment
  to know a new one everywhere.

Its outcome is then *unknown*, and the model is told to look before it makes the
call again: a deployment that nobody can say anything of may be out.

A server's name in the config can come to lead to another server. A task is
only ever asked after at the address or the command it was begun with
(`McpTaskTicket::connection`, a fingerprint, since an address may hold a key).
Under another one its outcome is unknown and nothing is sent.

## Leaving and coming back

A task is the server's. Where a background shell is stopped with the app, a task
is left alone, and **asked after again when the conversation is resumed**.

A remote server goes on with it meanwhile. A stdio server is a process of the
app's, which ends with the app and takes with it what it keeps in memory. Its next
process says that it knows no such task, and the outcome is *unknown* thirty
seconds into the resumed conversation. It is asked all the same: a server may
write its tasks down, or only pass requests on to a remote one.

The rest is the same for both:

- As a task goes to the background, a record of it goes into the conversation's
  file (`mcp_task`, `docs/sessions/rollout-records.md`): the server, the tool, the
  server's id for it, and when it began. It holds no argument and no key.
- **A resume** takes up every task whose end isn't in the file, under the id the
  model knows it by, its clock where it would be. One that ended meanwhile
  reports at once.
- **`/resume` to another conversation** stops asking after the tasks of this one,
  without stopping them, and coming back starts again.
- **`/fork`** takes them along, as it does everything in the conversation.
- **A rewind keeps them.** What was started was started.
- **`/clear` and `/archive` stop them**, as they do the shells: there is nobody
  left to report to.
- **Only one app asks after a task.** A conversation that is open elsewhere, or
  opened to read only, leaves it to the other
  (`docs/sessions/session-lock.md`).
- **`-p` leaves the open ones of the conversation it continues alone.**
- **`/worktree` is refused while one runs**, as it is while a shell does. A move
  starts the conversation anew in another place.

Up to sixteen that are over are kept in memory, for `mcptaskoutput` to show.

## What is left out

- **The experimental tasks of the 2025-11-25 protocol**, which had another shape
  and were withdrawn. There a tool says itself whether it runs as one
  (`execution.taskSupport`). One for which it is `optional` gets a plain call. One
  for which it is `required` refuses a plain call, so it is not offered to the
  model, and the server's page in `/mcp` says why (`mcp::task_only_tools`). A
  server's newer version usually has today's tasks. `npx` can pick the older one of
  its own accord: 1.0.0 of `@modelcontextprotocol/server-everything` where Node.js
  is older than the 24 that the later ones ask for. `@latest` after the package's
  name gets the newest.
- **Ctrl+B during the first ten seconds.** It would save a few of them.
- **A task that a server begins as its call is being given up.** The answer that
  has its id comes to nobody, so nobody can stop it. A server lets go of a task
  of its own accord after a time (`ttlMs`).

## Where it lives

- `src/mcp/tasks.rs`: the handle, what `tasks/get` says, and the requests.
- `src/llm/mcp/manager/tasks.rs`: each task's follower, a thread that sleeps
  between questions; the wait, the end, the stop, the ticket, and the goodbye a
  stopped one's server gets, which a quit waits a second for.
- `src/llm/mcp/manager/task_tools.rs`: the model's two tools.
- `src/app/background.rs`: the row it is in the list beside the shells
  (`BgKind::McpTask`), and how its end reads.
- `src/tui/background.rs`: `follow_tasks`, `on_task_started`, `on_task_news` and
  `on_task_ended`, from the events of the same name.
- `src/tui/recorder.rs`: the record.

The extension covers `tools/call` alone, so a prompt or a resource is never one.
`Mcp-Name` carries the task's id on its requests, for a proxy to route by
(`docs/extensions/mcp.md`).

## Testing

- `src/mcp/tasks.rs`: the handle, each state a task can be in, and what is made
  of one that lacks something.
- `src/llm/mcp/manager/tasks.rs`, `task_tools.rs`: a scripted server
  (`fixture.rs` beside them) whose tasks work, ask, end, fail, are forgotten or
  answered by another server, with `Patience` cut to milliseconds. The tests wait
  for an event or a request, never for a length of time.
- `src/app/tests/background.rs`, `src/ui/tests/background_view.rs`, `footer.rs`: the
  row among the shells, its pages, the counts and the notices.
- `src/tui/recorder.rs`, `src/session.rs`: the record, and what a resume takes up.
- `scripts/smoke.sh 217`: the running app over a stdio server. Two calls go to
  the background after the ten seconds, one is stopped from the list, and the
  other is found again by a resumed conversation.

A server to try it with is the protocol's reference server,
`npx -y @modelcontextprotocol/server-everything@latest`. Its
`simulate-research-query` runs as a task, with a question on the way if `ambiguous`
is true, and `trigger-elicitation-request-async` as one that waits for a form. The
first takes four seconds, too few to go to the background. It works out how far it
is from the clock, so a slower clock makes a longer job. This entry's takes twenty
seconds:

```json
{
  "mcpServers": {
    "everything": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-everything@latest"],
      "env": {
        "NODE_OPTIONS": "--import=data:text/javascript,const%20r=Date.now,s=r();Date.now=()=>s+(r()-s)/5"
      }
    }
  }
}
```
