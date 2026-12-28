# MCP tasks — work a server goes on with

Some of what a server does takes minutes: a render, a build, a report over a
large database. Such a server can answer a tool call with a **task** instead of a
result: a handle to ask after until the work is done. The turn goes on without
it, and its result comes when it is there.

The protocol calls it the tasks extension (`io.modelcontextprotocol/tasks`,
2026-07-28). It is the server that decides, call by call: there is nothing for the
user or the model to ask for, and nothing to turn on.

```
❯ Render the intro in 4K

● Studio - render (MCP)(scene: "intro", quality: "4k")
  ⎿  Running in the background (↓ to manage)

● The render is under way. I'll tell you when it is done; meanwhile, what
  should the title say?

✻ Hatched for 3s · 7:44 PM · 1 MCP task still running
```

and a minute later, of itself:

```
● MCP task "studio - render" completed

● The intro is rendered: out/intro-4k.mp4, 1.2 GB.
```

## Straight to the background

By answering with a task the server has decided that the work goes on without the
call. So the call is over with that answer, the task is in the background, and the
turn goes on (`McpManager::keep`). The model reads under which id the task goes on,
what the server said, and that it is notified, so it shouldn't make the call again.
It is to go on with something else or end the turn, and can wait with
`mcptaskoutput` where the next step needs the result.

**A short job costs a turn more** this way: the model is told of its end and not
handed it. Waiting a while to see whether a job is short would hold the turn up for
every long one, and a server with little to do can answer with the result itself.

**A task that is over already stays with its call.** A server may answer with one
it has finished (`McpTask::over`). Nothing of it goes on, so the call asks for the
result and returns it.

**Two callers wait for the end**, however long it takes, for they have no later
turn to be told in: a subagent (`docs/agents/subagents.md`), and a run with nobody
there (`docs/cli/headless.md`). What the server says it is doing stands under a
subagent's running call:

```
  Calling Studio… (ctrl+o to expand)
  ⎿  Studio - render(scene: "intro") (6s · Pass 1 of 8…)
```

**Esc while a call waits stops the task too**, and its server is told
(`tasks/cancel`). One in the background is left alone when the turn is stopped, as
a background shell is.

**A server has thirty-two running at most** (`MAX_RUNNING`), those of subagents
among them. Each has a thread that asks after it, and it is the server that says
whether a call becomes one. So a call to a server that has them all running isn't
made, and the model reads that it can make it again once one is over, or stop one.
Calls that were on their way already may bring more: the server is told to stop
those, and the model that it was.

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
keeps tasks, or there is one to look after, whether or not its server, or any, is
connected (`McpManager::has_calls`). They are `agentoutput` and `agentkill` for a
server's work, in their words:

- **`mcptaskoutput`** says how a task stands, and has its result once it is over.
  With `wait` it waits for the end, up to 600 seconds, and shows the server's
  words meanwhile. Ctrl+B ends the wait, not the task.
- **`mcptaskkill`** stops one. What it has done already stays done, and the tool
  says so.

```
● McpTaskKill(studio - render)
  ⎿  Stopped (task m8apr49o6 · studio - render · 1s)
     Its server was told to stop. What it has done already stays done.
```

How the task stands is the first row, and what there is to say of it comes right
under that, as a command's output does, with no blank row between.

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
- **One that was taken back unanswered is put again** if the task comes to wait for
  it again. A key stands for one question as long as the task runs, so nobody has
  answered this one, and the task would wait for good. It counts as another of the
  sixteen, or a server could keep it coming and going.
- **One the task no longer waits for** leaves the screen, or is never put. It goes
  alone: the next of those that came with it is put, and an answer the user gave
  to it already is not sent, since a server may refuse the others for it. It is
  kept, and goes if the task comes back to that question.
- **The tasks of one server have sixteen questions open at most**, as a connection
  has (`MAX_OPEN`). Any more are put once there is room: the server goes on listing
  them.
- **Answers to questions that came together go back together.** A server may take
  some of what it waits for, and doesn't have to.
- **An answer that doesn't get through** is sent until it does. One the server
  *refuses* three times ends the task here, with its reason: without it the
  server would wait for good.
- **What was asked, and how it went,** hangs under the notice of the end, as it
  does under the cell of a call that waits:

  ```
  ● MCP task "studio - publish" completed
    ⎿  User accepted “Publish it to the channel?”
  ```

  An answer from before a quit is not there after the resume: a task's record has
  only what it takes to ask after it.

## Asking after it

The app asks (`tasks/get`) at the pace the server names (`pollIntervalMs`), kept
between a quarter of a second and thirty, and every two seconds if it names none.
The extension has a way to be told as well, over the change stream
(`notifications/tasks`). This app doesn't use it: a host must be able to ask
anyway, and a server that keeps tasks is seldom one that keeps a stream open.

**A server that can't be reached** isn't a task that failed. The connection may
be made again, by the app or by the user from `/mcp`, and the task is asked after
over the new one. What ends it is time:

- **Five minutes** without any news of it (`Patience::silence`).
- **Thirty seconds** of a server that answers, and says each time that it has no
  such task (`Patience::unknown`). One that keeps tasks in several places can take a
  moment to know one everywhere, a new one or all of them as it comes back. So they
  begin with the first such answer: how long the server was away before it is no part
  of them, and going away again starts them anew. The five minutes go on meanwhile.

Its outcome is then *unknown*, and the model is told to look before it makes the
call again: a deployment that nobody can say anything of may be out.

A server's name in the config can come to lead to another server, and so can the
same lines of it: `https://${HOST}/mcp` is wherever `HOST` says on the day. A task
is only ever asked after, or stopped, at the address or the command it was begun
with, its variables filled in (`McpTaskTicket::connection`, a fingerprint, since an
address may hold a key). Under another one its outcome is unknown and nothing is
sent.

What it was begun with is what its call went out on. A server may take a minute to
answer a call with a task, and by then the user may have connected it again, or
have edited where its name leads. So the answer comes with its connection
(`McpManager::converse`), and the one there is by then isn't asked for.

**The same address may have another task under the id.** Another key in a header,
another variable or another sign-in leads to another account, and a server that is
started again may count its tasks from one. The extension wants ids nobody can
guess, so it takes a server that doesn't keep to it. But that task's result would be
told as this one's, and a stop would end work nobody meant. So what has its id must
have been created when the task was (`createdAt`, ten seconds apart at most:
`McpTask::was_created`), each time it is asked after. If it is another one, the
outcome is unknown. That goes for the connection that began the task too: a remote
server can be started again behind it, and nothing shows.

For the same reason it is looked at right before it gets an answer or is told to
stop, however lately it was asked after. That look also says what it waits for by
then, and only those answers go to it.

A server that doesn't say when it created a task is taken at its word on the
connection that began it. Over any other, that leaves the outcome unknown as well.

The key itself isn't compared. One that is renewed, or a sign-in that is made again,
mostly leads to the same account, whose task is there and still has its result.

## Leaving and coming back

A task is the server's. Where a background shell is stopped with the app, a task
is left alone, and **asked after again when the conversation is resumed**.

A remote server goes on with it meanwhile. A stdio server is a process of the
app's, which ends with the app and takes with it what it keeps in memory. Its next
process says that it knows no such task, and thirty seconds later the outcome is
*unknown*. It is asked all the same: a server may write its tasks down, or only
pass requests on to a remote one.

The rest is the same for both:

- As a task goes to the background, a record of it goes into the conversation's
  file (`mcp_task`, `docs/sessions/rollout-records.md`): the server, the tool, the
  server's id for it, and when it began. It holds no argument and no key. An id
  with one of the user's secrets in it, which a server can choose after a call that
  handed it over, is left out, and the outcome is unknown after a quit.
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
- **`/worktree` and `/cd` are refused while one runs**, as they are while a shell
  does. A move starts the conversation anew in another place.

Sixteen that are over are kept in memory, for `mcptaskoutput` to show. One whose
end the app has yet to tell of is kept beside them
(`McpManager::done_with_task`): of a conversation taken up again, any number may be
over by the time the app comes to the first.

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
- `scripts/smoke.sh 219`: the running app over a stdio server. Two calls go to
  the background at once, one is stopped from the list, and the other is found
  again by a resumed conversation.

A server to try it with is the protocol's reference server,
`npx -y @modelcontextprotocol/server-everything@latest`. Its
`simulate-research-query` runs as a task of four seconds, with a question on the
way if `ambiguous` is true, and `trigger-elicitation-request-async` as one that
waits for a form.
