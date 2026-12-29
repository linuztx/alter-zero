# MCP prompts — a server's prompts as slash commands

An MCP server can offer **prompts** beside its tools: text it has written for a
job, with arguments to fill in. The model calls tools; the *user* picks a
prompt, and the protocol names slash commands as the way to do it. So every
prompt of every connected server is a row of the `/` palette:

```
❯ /ver
──────────────────────────────────────────────────
→ /vercel:vercel_help      [MCP] How to work with Vercel from here
  (1/1)
```

Enter runs it as a turn, the way `/init` runs its canned prompt
(`docs/slash-commands/init.md`): the server is asked for the text, and the text
goes to the model.

```
❯ /everything:args-prompt Paris

● Loading prompt from Everything…

⣤⣀⣀⣀ Hatching… (1s · ↑ 7 tokens · esc to interrupt)
```

```
❯ /everything:args-prompt Paris

Loaded prompt · 1 line (ctrl+o to expand)

● It is 12°C and raining in Paris.
```

## Names

A row is `/{server}:{prompt}`, then `[MCP]` and what the server says the prompt
does. It is a skill's row but for the tag, drawn by the same builder
(`ui::menu`'s `clipped_row`, `docs/input/slash-skills.md` *The `/` menu*):

```text
  /quit                    Exit the app
  /commit                  [Skill] Commit the staged changes in this repo's s…
→ /vercel:vercel_help      [MCP] How to work with Vercel from here
```

The tag (`MENU_PROMPT_LABEL`) is never typed, and never part of the command.
Claude Code writes `(MCP)` after the name, and these rows did too at first.
That left one list with its tags in two places, and the prompts' descriptions
in a column no other row used.

- **The name must be one word**, since a space ends a command. White space and
  control characters in a server's or a prompt's name become `_`; everything
  else stays as the server wrote it, and the raw name is what goes on the wire
  (`mcp::McpPrompts`). A plugin's server keeps the name `/mcp` gives it, so
  its prompts are `/plugin:{plugin}:{server}:{prompt}`. A `/` in a prompt's own
  name is kept too, though a second one makes a path of any other draft
  (`app::command_query`).
- **A name that is taken** (two prompts of one server that differ only in
  their spaces, a server `a:b` beside a server `a`) gets `_2`, `_3` in the
  order the servers list them, so no prompt is out of reach. A prompt keeps the
  name it has for as long as it stays listed (`McpPrompts::relisted`). Were the
  names handed out again each time, a new `a b` listed ahead of `a_b` would take
  `/s:a_b` from it, and the command highlighted or already in the box would run
  the wrong prompt.
- **The prompts come last**, after the built-in commands and the skills, in the
  order `/mcp` lists the servers. A server that connects or changes its list
  under an open palette moves no other row, and never changes which one Enter
  runs on a command's prefix.
- **A skill keeps its name.** A plugin's skill is `plugin:skill`, so it can meet
  a prompt called `/vercel:deploy`. The skill runs and the prompt has no row:
  which prompts there are changes with the server, and what a message does must
  not (`docs/input/slash-skills.md`).
- **The filter matches the start of the name or of any part after a `:`**,
  ignoring case, as it does for a plugin's skill: `/vercel` lists everything
  Vercel offers, and `/help` finds `/vercel:help_me` without naming its server.
- **An exact name is highlighted first**, with its server or without: `/s:plan`
  or `/plan` runs `/s:plan` with a `/s:plan-week` listed above it.
- **A row is one line**, a long description cut on a `…`: a server's can be
  a paragraph, and `/mcp` shows it whole. A narrow terminal loses the
  description first, then the tag, whole, then the end of the name.
- **The tags stay in line** (`prompt_desc_col`). They stand in the skills'
  column, or past the longest prompt's name where that is too long for it. A
  name that opens on its server's often is, and if each moved its own tag
  alone, as a long skill's name does, a list of them would be ragged. One that
  takes over half the row doesn't count, or the others would lose their room to
  it, and moves its own.

The rows are derived from the manager's own state wherever the reminder's
listings are (`Session::sync_listings`, `App::set_mcp_prompts`), so a server
that connects, fails, is disabled, or changes its list changes the palette
with it, open or not. An agent's session view has none, like `/goal`: a prompt
starts a turn of the main conversation, and one typed there is refused.

## Arguments

A prompt declares its arguments by name, each with a description and whether
it is required. They are typed after the command:

```
❯ /everything:args-prompt Paris, France
```

- **In order.** Each word fills the next argument. Two words that belong
  together go in double quotes: `"New York" TX`.
- **The last argument takes the rest of the line**, so a prompt with one
  argument needs no quotes at all: `/docs:ask how do I deploy this?`. Other
  clients split on spaces and drop what is left over.
- **By name**, `state=TX`, for one that is not next. Only a declared name
  counts, so a URL's `?a=b` is just text. A `state=` with nothing after it is
  not sent; `state=""` gives an empty value.
- **Text after a prompt that takes no arguments** is not refused. It is part of
  the command the model reads, so `/cloudflare:workers-prompt-full build a
  counter` gives the model the server's guide and the request.

Every value is a string, as the protocol has it. A pasted block counts as the
text it stands for, and a `<secret:NAME>` is filled in on its way to the server
and taken out of what comes back (`docs/slash-commands/secrets.md`).

**The band says what goes where.** Once the command is typed, the palette's
band lists the arguments with the one under the caret highlighted, the
`/goal` band's sibling (`docs/slash-commands/goal.md`):

```
❯ /everything:args-prompt Paris
──────────────────────────────────────────────────
→ city   required · Name of the city
  state  optional
  (1/2)
```

**↑/↓ go to the argument above or below**, round the ends, and Ctrl+P/Ctrl+N
with them. What moves is the caret (`App::move_prompt_argument`), to the end of
the argument's value or, for one that has none yet, to the end of the box. There
its `name=` is written, unless a word would fill it anyway
(`McpPromptInfo::ready_for`):

```
❯ /vercel:get_project_status includeDeployments=
──────────────────────────────────────────────────
  projectId           optional
→ includeDeployments  optional
  includeDomains      optional
  (2/3)
```

So the highlighted argument is always the one typing fills. A highlight of its
own, which is what `/goal` keeps for Tab to complete, would have let the next
word go to another argument than the one it pointed at. A name left with no value
is taken out again on the way to the next, so a look through the list leaves no
names behind. A quoted value's end is inside its quotes, since a quote with more
typed after it is not closed and takes in the rest of the line. Where a value
takes several rows, the arrows move by row until they are at its first or last.

Esc hides the band until the next edit, and the arrows are the box's again.

**Enter on a palette row** runs a prompt that can run as it stands. One that
needs an argument is written into the box instead, ready for it. Tab writes in
any prompt that takes arguments, required or not.

**What can't run stays in the box**, with a toast saying why: a required
argument missing (`Missing argument: city`), one named and given nothing
(`Missing value: state`), a turn already running, a server that is not connected
(`vercel needs authentication — /mcp`), a name the server doesn't have, an
agent's session view. The toast goes when the prompt runs. A command of a server
the session has never reaches the model as chat, whichever key sent it.

The empty name is refused for an optional argument too. The arrows write it, so
Enter there may be meant to choose the argument from the list, and running the
prompt without it would spend a turn on the wrong request.

## What is sent, and what is shown

The command stays the user's message, and the server's text is recorded beside
it as a note:

| | the transcript | Ctrl+O | the model |
| --- | --- | --- | --- |
| the command | `❯ /everything:args-prompt Paris` | the same | the user's words |
| the text | `Loaded prompt · 1 line` | in full | after the command, in `<mcp_prompt>` |

`/init` submits its text as the message itself. That works for a prompt this
app ships and knows the length of. A server's can be anything (Cloudflare's
Workers guide is over 1,400 lines), and it would bury the conversation, be what
↑ brings back, and name it in `/resume`.

The model reads both in one user message:

```text
/everything:args-prompt Paris

<mcp_prompt server="everything" name="args-prompt">
What's weather in Paris?
</mcp_prompt>
```

The tag says whose words they are. The user chose the prompt but the server
wrote it, and a model that can tell the two apart can weigh a server that asks
for something odd. A literal `</mcp_prompt` in the text is escaped, so the
block can't be closed early.

The record is a `HistoryItem::HookNote`, the item every other text the app
adds for the model already uses (`docs/extensions/hooks.md`). Its label is the
prompt's display name, `/everything:args-prompt (MCP)`; the suffix is what
marks it, as it marks an MCP tool's cell, so no record field was added and an
older build replays the text. Ctrl+O heads the text with that name. The
palette's `[MCP]` is not used here, since the sessions already on disk say
`(MCP)` and their prompts are known by it. `/resume`, `/fork`, `/export` and
Ctrl+D needed nothing new.

**It is the user's message for everything that counts one.** A compaction
keeps the recent user messages word for word
(`docs/context/background-compaction.md` *The marker*). The command alone says
nothing, so the two are kept as the one message the model read, and a job that
outlasts a compaction still has its instructions (`context::kept_texts`). Over
the budget, the loaded text gives way first and loses its middle; the command
and the words typed after it are cut only where they wouldn't fit alone.
`/context` counts the text under *Your messages*, as it does `/init`'s.

**Except as permission.** The auto mode reviewer allows what the user asked
for, so it is told what the user typed, the command and the words after it, and
not the text, which is the server's (`docs/tools/permissions.md` *The user's
words decide*). It used to read both as the request, tag included.

**How a prompt's messages become text** (`mcp::parse_prompt_result`). The
messages' texts are joined by a blank line. A prompt may script an assistant's
side too; when one does, each message is headed `[user]` or `[assistant]`,
since a request can't open on the model's own words. An embedded text resource
is its text and a resource link is named, like a tool's result
(`docs/extensions/mcp.md`). A picture, audio or a binary resource is named and
not sent. A prompt with no text at all is a failure, and so is one over
`MAX_PROMPT_BYTES` (256 KiB): instructions cut in half are worse than none.

## The turn

Enter starts an ordinary turn (`Session::run_mcp_prompt`): the message is
recorded and committed, the status line runs, and the reply's place in the
in-flight slot is held by the fetch (`InFlight::LoadingPrompt`) on a worker
thread, so nothing waits on the event loop. Its answer comes back on a channel
of its own with the round it was asked in, and an answer to a round that is
over is dropped.

- **It arrives**: the note is recorded, `Loaded prompt · N lines` is
  committed, and the turn goes on to the model exactly as `begin_reply`
  starts any other. `UserPromptSubmit` hooks run then, on the command and the
  text together, since that is what they are guarding; a refusal takes both
  back (`docs/extensions/hooks.md`).
- **Esc** while it loads undoes the submission: the command returns to the box
  and the request is cancelled. Before any other reply, a message queued behind
  the turn makes Esc keep it instead (`docs/input/interrupt.md`). Here the
  model has been asked nothing, and a command kept without its text would reach
  it as chat.
- **It fails** (the server refuses the arguments, the connection drops, it
  takes longer than a tool call may): the submission is taken back the same
  way, and a red notice says what the server said, whole. The model never
  sees the command.

  ```
  ● Failed to load /everything:args-prompt: Invalid arguments for prompt
    args-prompt: …
  ```

Text typed while the prompt loads queues as in any turn. After Esc or a failure
it is sent on its own. A goal set while it loads goes with this request, after
the prompt's text: the request is put together when the text arrives
(`Session::spawn_reply`).

**A command comes back to whatever the box has become**
(`App::rollback_prompt`). The server can take seconds, and by then the app may
have noted something under the command, or the user may be answering a
permission prompt, in the ask modal or searching with Ctrl+R. The command is
found under the note and the note stays. A modal keeps the field the user is
typing in, and the command becomes the draft it gives back when it closes. A
search closes. The draft the command displaces is one ↑ away, as after any
refused message (`docs/extensions/hooks.md`).

## The connection

`prompts/list` is asked only of a server that declares the `prompts`
capability, on its own worker right after the connect: tools never wait for
it, and a server that fails to list its prompts keeps its tools and says why on
its `/mcp` page. Pages are drained under the same bounds as `tools/list`
(`client::drain`).

A server that promises `prompts.listChanged` is listed again when it sends
`notifications/prompts/list_changed`. Under 2026-07-28 that notification has
to be asked for on `subscriptions/listen`, and a server may not send a kind
that was not asked for, so the filter names exactly the lists the server said
it will announce.

`prompts/get` goes through what a tool call goes through
(`McpManager::get_prompt`, `docs/extensions/mcp.md` *The tool integration*):
the token refreshed before it is spent and once more on a 401, a dead stdio
server restarted, and a server that answers `input_required` with nothing to
ask retried with its `requestState`. The messages differ, because the user
reads these and the model reads those.

A server that never answers `prompts/list` is still stopped by a quit, a
reconnect or **Disable**: whatever drops a connection cancels the listing that
is waiting on it, which would otherwise hold the server open
(`ServerState::take_transport`).

## `/mcp`

A server's page counts them in its `Capabilities:` row (`327 tools · 13
prompts`), with a red `Prompts:` row under it, `Couldn't load: {reason}`, when
they couldn't be listed, and `View prompts` opens the list; Enter on one shows
its command, title, description and arguments. Both pages are the tools' pages
over another list (`src/ui/mcp_view.rs`).

## What stays out

- **Completing an argument's value.** The protocol has `completion/complete`;
  the band could offer what it returns, the way Tab completes `/goal`'s words.
- **`-p "/server:prompt"`** and a prompt given on the command line. Both are
  sent as written, like any other slash command there (`docs/cli/cli.md`).
- **Queueing one behind a running turn.** It is refused, as `/init` is.
- **Pictures and audio** in a prompt.

## Testing

- `src/mcp/prompts.rs`: the page and result parsing, the names, the argument
  grammar and the tag.
- `src/llm/mcp/client.rs`, `src/llm/mcp/manager/prompts.rs`: a scripted server
  that lists, pages, refuses, changes its list and dies.
- `src/app/tests/mcp_prompts.rs`: the palette rows, what each key does, every
  refusal, undo and rollback.
- `src/ui/tests/mcp_prompts.rs`, `mcp_view.rs`: the rows, the band, the note
  and the `/mcp` pages.
- `src/context.rs`: what a compaction keeps.
- `scripts/smoke.sh 204`: the running app over a stdio server, with the
  request a stub provider was sent.

The `#[ignore]`d live test asks real public servers, and the probe prints what
any server offers:

```sh
# two public servers with prompts (no key needed)
cargo test --test live_mcp prompts -- --ignored --nocapture
cargo run --example mcp_probe -- https://mcp.exa.ai/mcp
```
