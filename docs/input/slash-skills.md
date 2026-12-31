# `/name`: run a skill

Date: 2026-12-22

## Goal

A message that opens with **`/`** and a skill's name runs that skill. The
instructions are loaded before the model reads the message, and the words
after the name say what to do with them:

```text
❯ /commit only the parser changes

● Skill(commit)
  ⎿  Successfully loaded skill

● Two files are staged…
```

`/` lists the skills under the commands, so a skill is found where commands
are. `$name` keeps its own job (`docs/input/skill-mentions.md`): it **mentions**
a skill anywhere in a sentence and leaves the decision to the model.

| | `/commit …` | `… $commit …` |
| --- | --- | --- |
| Where | the start of a message | anywhere in it |
| Who loads the skill | the app | the model |
| When | before the first reply ([one exception](#when-the-name-is-sent-alone)) | if the model takes the mention as a request |

## What the references do

- **Claude Code** lists skills in the `/` menu beside its commands and runs
  one when a message opens with `/name`. The app puts the whole `SKILL.md`
  into the conversation as a user message. Two frontmatter keys say who may
  start a skill: `disable-model-invocation: true` leaves it to the user, and
  `user-invocable: false` leaves it to the model and out of the menu.
- **codex** has no `/` for skills. It reads the `$name`s out of the submitted
  text and injects each `SKILL.md` as a user message.

## Why the app makes a `skill` call

Three ways to get the instructions to the model were weighed:

1. **The name only.** The text goes out and the tool's description asks the
   model to call `skill`. That is what a `$` mention does. It costs a round
   trip and depends on the model complying, which is the wrong trade for
   something the user typed as a command.
2. **The body as a user message**, as both references do. It always loads, but
   it is a second path into the context: its own record in the rollout, its
   own cell, its own check for "already loaded", and hooks that match `Skill`
   never see it.
3. **The body through the `skill` tool, called by the app.** The app writes
   the call the model would have made, and the executor answers it as it
   answers any other. This is what was built.

The third is the *pre-seeded call* `docs/input/skill-mentions.md` names as the
answer should a mention ever need to be certain. Everything downstream of a
`skill` call already exists and applies unchanged: the `● Skill(commit)` cell,
the body on `ToolCall::context_output`, Ctrl+D, `/resume`, `/fork`,
compaction, `PreToolUse` and `PostToolUse` hooks with the matcher `Skill`, the
masking of secrets, and the check that a skill already in context is not
loaded twice (`docs/extensions/skills.md` *Load once while the instructions
remain in context*).

## The rules

**Only the start of a message.** The `/` is its first character. The name runs
to the first space or line break and has to be a whole skill name, so
`/commit, please` starts nothing and `ask /commit` is a sentence. A line that
opens with `/` further down a message starts nothing either.

**Built-in commands win.** A skill named `init` never takes `/init`. It has no
row, `/init with words after it` goes out as the plain message it has always
been, and `$init` still mentions it. A speed tier's row (`/fast`,
`docs/llm/fast-mode.md`) or `/persistent` (`docs/llm/persistent-mode.md`) only
hides a skill of its name from the list: which of them there are changes with
the model, and what a message does must not. An
MCP server's prompts change with the server, so one called `/vercel:deploy`
gives way to a plugin's skill of that name, row and all
(`docs/extensions/mcp-prompts.md`). Its skills give way too
(`docs/extensions/mcp-skills.md`), and between the two of them the skill has the
name.

**The words stay in the message.** Nothing is cut from it and nothing is
substituted into the skill: `$ARGUMENTS` in a body is left as its author wrote
it (`docs/extensions/skills.md` *Why there are no arguments*). The message
keeps `/commit only the parser changes` in the transcript, in ↑ and in the
context, and the body arrives right after it.

**No second copy.** Starting a skill whose instructions are still in context
gets the executor's one-line reminder in place of the body.

**A path is sent, a typo is not.** A second `/` ends the search for a command,
so `/etc/hosts is wrong?` and a bare `/etc/hosts` are messages. After a `:` it
is part of an MCP prompt's name, as in `/notes:daily/plan`, or of the address of a
server's skill, `/docs:skill://billing/SKILL.md`. `/comit` stays in
the box under `No matching commands`, as a mistyped command always has.

## Who may start one

`SkillMetadata::invocation` holds the two frontmatter keys, for a skill in a
skills folder and for a plugin's skill or command alike:

| Frontmatter | `/` menu, `/name` | `$` menu, listing, the model's own call |
| --- | --- | --- |
| neither | yes | yes |
| `disable-model-invocation: true` | yes | no |
| `user-invocable: false` | no | yes |

Only `true` and `false` count, in any letter case; anything else leaves the
key at its default, as an unknown key is ignored.

A skill only the user may start is not in the `<system-reminder>`, so the
model does not know it is there. If it calls one anyway, from an earlier turn
or a file it read, the call is refused with the reason, and with what the user
would type: `Only the user can start the skill deploy, by sending /deploy.`
(`llm::skill::withheld_skill_message`). The refusal comes before any hook is
asked, in the main conversation and in a subagent. Once the user has started
it, the instructions are in context and the model follows them; calling it
again gets the usual reminder. A skill nobody can start gets the answer an
unknown name does: one with both keys set, or one of the user's alone whose
name a command has.

The `skill` tool is still offered when every skill that is on belongs to the
user: the app's own call needs it in the request.

## The `/` menu

`App::commands` adds one row per skill after the commands and speed tiers and
ahead of the MCP servers' prompts, in the order the skills were found, the MCP
servers' last. `CommandEffect::Skill` is what tells them apart, and
`CommandEffect::McpSkill` one of a server's.

- **Matching.** A row matches on the start of its name, or of any part after
  a `:`, so `/gre` finds a plugin's `hello:greet`. A row whose whole name was
  typed comes first; otherwise the order stands, so `/com` and Enter still run
  `/compact`.
- **Enter** on a skill fills in `/name ` and waits for the rest. When the name
  was typed in full there is nothing to fill in, and Enter sends the message.
- **Tab** always fills in the name.
- **Shift+Enter** and **Alt+Enter** on a name typed in full add a line, as
  they do in any message.
- **While a turn runs**, Enter on a full name steers the running turn, as for
  any message. Once the name is filled in, Tab queues it for the next one.
- **In an agent's session view** the message goes to that agent, which loads
  the skill into its own context.

A skill's row is one line:

```text
  /quit                    Exit the app
→ /commit                  [Skill] Commit the staged changes in this repo's s…
```

The `[Skill]` tag (`MENU_SKILL_LABEL`) is there because Enter runs a command
and only fills in a skill's name, and nothing else on the row says which it
is. The brackets keep it from reading as the description's first word. The
description ends on `…` at the edge, because skill descriptions are written
for the model and run to several sentences. A terminal with no room for the
whole tag shows the name alone. A name wider than the column keeps its
characters and the description starts after it.

The `$` picker draws its rows with the same builder (`ui::menu`'s
`clipped_row`), so a skill stands in the same place in both lists. It leaves
the tag out, since it lists nothing but skills, except on a server's, which is
tagged `[MCP]` there. An MCP prompt's row is this one
too, with `[MCP]` for its tag (`docs/extensions/mcp-prompts.md` *Names*), and a
server's skill has `[MCP skill]`.

**↑ and ↓ keep browsing the history.** `/commit` is an ordinary message, so it
is in the history, and recalling it opens the palette as typing it would. The
arrows then have two jobs. While the draft is still exactly what was recalled,
they walk the history, as they do past any other entry; the palette gets them
once the draft is edited. Enter acts on the row either way.

The `/skills` page titles its preview with what to type for the highlighted
skill (`SkillMenuRow::typed`): `/name`, or `$name` for one that `/name` does
not run.

## The call

`llm::skill::SkillStarter` turns a message into the call: the name after the
`/`, unless it is a command's, looked up among the skills that are on and that
the user may start. `SkillStarts` keeps a run's calls and hands each to
`run_agent` as a `PendingInput::Start`: a `ToolCallRequest` for `skill` with
an id of the app's own, and whether the message **opened** the turn or was
steered into it.

`run_agent` takes what is pending at the top of every round and pushes it onto
the conversation. When a start is among it, that round **never goes to the
model**. The loop builds the assistant message that makes the call and sends
it down the same path as a reply that asked for tools. The model's first
request then already holds the message, the call and its result.

An app's round differs from the model's in four ways:

- it is not counted against **Max tool calls**, nor against `--max-turns`,
  which counts model replies;
- it skips the check for calls that cannot run, which is where the model's
  own call for a user's skill is refused;
- several starts taken together are one round, with one call per skill;
- it leaves the count of unfinished replies alone.

### Where the messages come from

- **The turn's own message**: `ReplySource::spawn`'s `prompt`. Several
  messages queued with Tab go out as one turn, joined by line breaks, and each
  one starts its skill. `SteerQueue::open_with` carries them unjoined to the
  backend, which believes them only if they join into the prompt it was given;
  a turn that was handed none, or another turn's, starts nothing.
- **A steered message**: the round that takes it off the queue makes the call
  right behind it.
- **A message to an agent**, from its session view: its first message there
  and any it takes while running. The words of the agent that launched it
  never start a skill, nor do an `agentsend`'s, and a type whose `tools:`
  leaves out `skill` gets the text alone.
- **Headless**: `alter-zero -p "/commit"` is a turn like any other
  (`docs/cli/headless.md`).

A turn the app starts itself (a background shell that finished, a goal going
on, `/compact`) has no message of the user's and starts nothing. Neither does
`/goal /commit …`: the message is the command, and what follows it is the
goal.

### The id says who called

The call's id is `app` and six random letters or digits
(`llm::skill::app_call_id`): nine characters in all, because Mistral's API and
the chat template of its open models refuse an id of any other shape, and the
other providers take it. It is recorded like any other id
(`docs/llm/prompt-caching.md`), so replaying the turn sends the same bytes.

GitHub Copilot bills by who caused a request: a premium request for the
user's, nothing for the agent's own tool rounds (`docs/providers/copilot.md`).
The first request of `/commit` ends on a tool result, which on its own reads
as the agent's. The user's message caused it, and the id is how
`copilot::initiator` sees past a call the app made to the message behind it.

Nothing is **allowed** by an id: a provider chooses those of the model's calls,
and could choose this shape. Auto mode's classifier is shown a skill's text, as
what the user told the agent to follow, when they started it and it is their
own, and it goes by what the app says of the call it made
(`SkillStarts::by_user`, recorded as `started_by_user`). One the agent loads,
and one the project brings, authorizes nothing (`docs/tools/permissions.md`
*The user's words decide*).

### When the name is sent alone

A tool loop of Claude's has to open on the thinking that started it, signature
and all, and only the API can write that block. A request that opens the loop
without one is answered **with thinking off**. That matters where the app
sends the thinking back, which is through Google Antigravity
(`docs/providers/antigravity.md` *Thought signatures*): Claude thinks through
a whole tool loop there, and one opened by the app's call would think through
none of it. So the message goes out as it is and the model makes the call, as
it does for a mention. `OpenAiClient::takes_app_calls` is `false` for Claude's
`-thinking` routes on that wire while thinking is on, and for nothing else.

The `skill` tool's description says what a message that opens with `/name`
means, so the model knows what is asked of it. A skill only the user may start
has no other way in and always gets the app's call.

The Anthropic wire has the same rule for a fixed budget (Haiku 4.5 and older
models), but the app never sends the thinking back there, so the model's own
`skill` call would lose it at the same point, on the request after the
instructions arrive, and cost one request more. It gets the app's call.
Adaptive thinking starts over on every request and loses nothing either way.

A gateway that serves Claude over chat completions cannot be told apart from
any other. That wire never carried thinking back, so an app's call there looks
like every tool round already does.

### When a skill does not load

The user asked for a skill's instructions, and a model without them would do
something else: a `PreToolUse` hook that refuses `/deploy` on a Friday must
not end in the model deploying its own way. So when the call of a message that
**opens** a turn fails, the turn ends before the model is asked anything:

```text
❯ /commit only the parser changes

● Skill(commit)
  ⎿  Blocked by PreToolUse hook: no commits on this branch

● Failed to load the skill commit, so the model wasn't asked: Blocked by
  PreToolUse hook: no commits on this branch
```

It ends the way a turn does on a provider's error: a `StopFailure` hook hears
of it, `-p` exits with it, and the message stays in the conversation, with ↑
to bring it back. The notice repeats the reason because a hook and a script
see no cell.

A skill can also be gone, or broken, before any call is made: the turn looks
for skills again as it starts, and what the `/` menu listed may no longer be
there. The message would then go out as plain words. `Session::start_turn`
asks which skills the messages start before it looks
(`App::skills_started_by`) and what is missing afterwards
(`App::missing_skill`):

- a name that started a skill a moment ago and starts none now;
- a name whose folder holds a `SKILL.md` that can't be read or parsed. The
  notice gives the reason every time, a script's first run included, where a
  toast says it once.

The turn ends on the same notice (`Session::fail_reply`), before the backend
or any hook hears of it. Every other name nothing answers to is a word, and
the message is sent.

A skill started by a **steered** message ends nothing. The turn has work under
way that the user did not ask to stop, so the red cell stays, the model reads
why, and the turn goes on.

### After a compaction

A compaction (`docs/context/background-compaction.md`) keeps what the user
wrote and drops the tool results, a skill's instructions among them. The model
can load a skill it chose again. One the user started needs more, twice over:

- a long message can be compacted **before the first request**, and the model
  would never read the instructions its cell says were loaded;
- a skill only the user may start is one the model can't call.

So when a summary is swapped into a running turn, the app calls again for each
skill the turn's messages started whose instructions went with it
(`SkillStarts::compacted`). The calls are a round of their own ahead of the
next request, and their cells follow the `Context compacted` one.

That can't go round for ever. The first round top after a swap measures the
context with the instructions back in it, and a second landing past the
ceiling ends compacting for the turn (`MAX_PAST_LANDINGS`), so the request
goes out with them.

Between turns nothing is loaded again: the next message starts what it needs,
and the model can load any skill but the user's own.

## Limits

- **A skill added by hand while the app is idle** is in neither the `/` nor
  the `$` menu until the next turn starts or `/skills` is opened. `/name` with
  words after it works before that, since a turn looks for new skills as it
  starts; a bare `/name` waits in the box as a typo does. One the agent writes
  is there when its turn ends (`docs/extensions/skills.md` *The walk re-runs
  every turn*).
- **Esc after `/commit`** keeps the message once the skill's cell is on
  screen, as it does after any tool call.
- The **offline demo** loads the skill for real and scripts only the reply
  (`docs/testing/dummy-backend.md`). It has no agent loop, so a message
  steered into a demo turn starts nothing.

## Testing

- `skills` (unit): what opens a message, and what does not; the frontmatter
  keys; the listing, the names and the `$` ranking without a user's skill.
- `app` (unit): the rows and their order, matching, Enter and Tab on a part of
  a name and on all of it, paths, agent views, the arrows on a recalled name;
  which names are missing and which are only words.
- `ui` (unit): one line per skill row, its tag whole or gone, the cut, a name
  wider than the column, the `$` picker's row beside it.
- `llm::agent` (unit): the app's round comes before the first request, counts
  against no limit, skips the pre-check, passes the hooks, and is made once
  per skill; a skill that does not load ends the turn it opened and no other.
- `llm::skill` (unit): which skills a compaction calls for again.
- `llm::backend` (unit, scripted provider): the first request holds the
  message, the call and the body; the name alone where thinking needs it; a
  steered message; a queued batch; an agent's messages and its launcher's; a
  file that went, for the lead and for an agent; an agent compacted mid-run.
- `stream` (unit): the demo loads the skill a message opens on, once a turn,
  and hides a stored secret in it.
- `tests/headless.rs`: a turn compacted as it runs, a message long enough to
  be compacted before its first request, in a window where every landing is
  past the ceiling too, and a broken `SKILL.md`.
- `tests/wire_history.rs`: a backend rebuilt for the next turn sends the same
  bytes for the app's call and its result, and on the Anthropic wire the
  result carries the cache marker.
- `scripts/smoke.sh` Phase 203: the menu, the fill, the demo's cell, a skill
  deleted between the menu and Enter, and against a fake provider the requests
  themselves, a steered message, a skill the turn before had just written and
  a headless run among them.
- `live_a_message_that_opens_with_a_skill_starts_it_before_the_model_is_asked`
  in `tests/live_openrouter.rs` (`#[ignore]`d): a real provider takes a
  request that opens on a call its model never made, and the model follows
  the instructions.
