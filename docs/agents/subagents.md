# Subagent definitions — `agents/*.md`

Claude Code's agent files, ported: the subagent types the `agent` tool can
launch are **markdown files on disk** — YAML frontmatter over an optional
system-prompt body — instead of two names hard-coded in a `match`. The
built-in `general-purpose`, `explore` and `fork` agents are seeded into
`~/.alter-zero/agents/` on first run, so the defaults are editable and a new
type is one new file. A type whose file says `context: fork` starts from a
copy of the conversation that launches it (`docs/agents/fork-agent.md`).

`docs/agents/agent-tool.md` is the tool itself (the launch, the roster, the session
view); this is only where a type's **definition** comes from and what it
changes about the run.

```
~/.alter-zero/agents/general-purpose.md   ← seeded, user-wide
~/.alter-zero/agents/explore.md           ← seeded, user-wide
~/.alter-zero/agents/fork.md              ← seeded, user-wide
{project}/.alter-zero/agents/reviewer.md  ← per project, wins over the above
```

## The file

```markdown
---
name: explore
description: Read-only search agent for broad fan-out searches …
model: inherit
tools: Bash, Read, Skill, mcp__*, ListMcpResources, ReadMcpResource
---

You are Alter Zero's explore subagent. …
```

| field | | |
| --- | --- | --- |
| `name` | optional | the type the model passes as `subagent_type`. Defaults to the file stem, so `reviewer.md` needs no `name:` |
| `description` | **required** | the one-line pitch the model chooses from — it is the whole basis for picking a type, so a file without one is refused |
| `model` | optional | a provider model id (`kimi-k3`) run this type on, or `inherit` for the session's own model. The seeded files say `inherit` rather than omitting it: the key is then *there* to edit |
| `tools` | optional | comma-separated allowlist. **Omit for every tool.** Built-ins are Capitalized (`Bash`, `Read`, `Write`, `Edit`, `Skill`); MCP tools keep their wire spelling (`mcp__deepwiki__ask_question`), and a trailing `*` globs (`mcp__deepwiki__*`, `mcp__*`). Reading the servers' resources is `ListMcpResources` and `ReadMcpResource`, as `ReadMcpResource(docs)` for one server's (`docs/extensions/mcp-resources.md`) |
| `context` | optional | `fork` (in any case) starts this type's agents from a copy of the conversation that launches them, on the session's model and the lead's tools (`docs/agents/fork-agent.md`). Omitted, or any other value, the agent starts fresh |
| body | optional | **the subagent's system prompt**, replacing the `prompts/alter_zero.md` persona for this type. Omit it and the type runs the session's own persona. A fork has no prompt of its own: its body is a standing directive, read after the fork note |

Unknown keys are ignored, not rejected (the `SKILL.md` rule): an agent file
written for another tool — `color:`, `allowed-tools:`, `version:` — loads
here unchanged. A file that cannot be parsed raises a toast naming it and is
skipped; one bad file never costs a session the rest.

The frontmatter parse is the **shared** `crate::frontmatter` module — the
same `---` split, the same plain/quoted/block scalars and indented
continuations `SKILL.md` frontmatter gets, comments included. That is why the
seeded files can carry `#` comments documenting `tools:` and `model:`: a
comment line is skipped by the scanner, so the file is self-teaching for
whoever opens it (the model included) without costing the listing anything.

## Roots

In precedence order — the **first** root to claim a name wins, so a project
can shadow a personal agent of the same name:

1. `{dir}/.alter-zero/agents` for **every directory from the cwd up to the
   project root** (the nearest `.git` ancestor), nearest first. These are the
   directories `AGENTS.md` discovery and the skill roots read
   (`project_doc::doc_chain`). Launching in `repo/packages/web/src` still finds
   the package's agents and the repo's; without a project root the cwd alone
   is read. Codex reads its own `.codex/agents` from the same directories.
   This walk replaced reading only the cwd and the project root
   (`docs/config/agents-dir.md`).
2. `{config_home}/agents` — `~/.alter-zero/agents`, following
   `ALTER_ZERO_CONFIG_DIR` like every other user-level config. Launched in
   `~`, it is the cwd's own row and is listed once.

Deliberately **no `.claude/agents`**, unlike skills. A `SKILL.md` is inert
markdown; an agent file names a *model* and a *tool allowlist*, and silently
inheriting another tool's agents would change which model a task runs on and
what it may touch. No `.agents/agents` either: skills are what Codex reads
from `.agents/`, and no agent reads definitions from there
(`docs/config/agents-dir.md`).

`ALTER_ZERO_AGENTS_DIR` **replaces** the whole list (the `*_DIR` convention),
which is also what makes a test run hermetic.

### Seeding, and the built-in fallback

The three defaults ship embedded in the binary (`prompts/agents/*.md` in the
repo, `include_str!`'d beside every other markdown this crate carries). At startup each is
**written into the user root when that file is absent** — so a fresh install
finds them on disk and can edit them, and a release that adds a default gets
it too. Deleting one brings it back next launch; to change a default, edit
it (that is what the seeding is *for*). A copy nobody edited is also kept
current: a release that changes a default replaces it, and leaves its new
version beside an edited one as `<name>.md.new`, which the walk never reads
(`docs/extensions/builtin-updates.md`). An `ALTER_ZERO_AGENTS_DIR` override is only
seeded — a missing default written, nothing replaced, removed or offered —
since it is somebody else's directory, perhaps one a team keeps in a
repository, which whoever runs the newest build must not rewrite.

If the walk still ends without one of them — no writable home, an
`ALTER_ZERO_AGENTS_DIR` pointed at a read-only directory — the embedded
definition is appended as the lowest-precedence entry. The `agent` tool's own
schema names `general-purpose` as its default, so that type existing is a
property the tool depends on, not a convenience.

### The `fork` type, and `context: fork`

The third default, `fork.md`, is frontmatter only: a description and
`context: fork`. What makes an agent a **fork** is that key, not the name
(`AgentDefinition::forks`): any type may say it, and a `fork.md` edited to
drop it starts fresh like any other. A fork starts with the lead's whole
conversation and runs on the lead's prompt, model and tools
(`docs/agents/fork-agent.md`), so of the other keys only `description`,
`tools` (what it may run, not what it is offered) and the body (a standing
directive) change anything; `parse_agent` reads its `model:` as `inherit`.

## What a definition changes about the run

`llm::backend::spawn_subagent_run` resolves the definition once, at launch:

- **tools** — `subagent_tool_specs(def)` filters `bash`/`read`/`write`/`edit`,
  the `skill` spec, the two that read MCP servers' resources
  (`docs/extensions/mcp-resources.md`) and every connected MCP tool through
  `AgentTools::allows`. `agent` is never in the set, whatever the file says:
  agents don't nest. Nor are the MCP task tools: a server's long job is waited
  for where a subagent called it (`docs/extensions/mcp-tasks.md`). The same
  predicate guards the **executor**, not just the
  offered specs: a model can name a tool it was never given (some providers
  pass one through), and a `tools:` line that only shaped the request would be
  a promise the executor doesn't keep — a withheld call resolves as a
  recoverable error naming the tool and the type, so the agent picks another
  way in the same round. A type that excludes `Skill` loses the skills
  `<system-reminder>` with it, the tool-and-listing pairing `docs/extensions/skills.md`
  keeps everywhere. Past the window's budget the allowed MCP tools leave the
  specs for `toolsearch` to load, as the lead's do, and the briefing names
  them (`docs/tools/tool-search.md`).
- **model** — `AgentModel::Named(id)` swaps `ModelConfig::model` for this run
  (same provider, base, key and temperature) and clears the thinking mode and
  the vision flag, which describe the *session's* model and not this one.
  `inherit` (or an omitted key) changes nothing.
- **system prompt** — the body replaces the persona, keeping the environment
  and scratchpad blocks (`{body}` → environment → scratchpad → subagent note):
  those are runtime facts about *this* session — the date, the os, the user,
  the cwd, where temporary files go — and a subagent that doesn't know them
  writes into `/tmp` and guesses the year. With no body the prompt is exactly
  what it was before this feature: the session's own assembled prompt plus
  the note — as the run made it, a `--system-prompt` persona and
  `--append-system-prompt` text included, while a body replaces those too
  (`docs/context/system-prompt.md`).

An unknown `subagent_type` no longer silently becomes `general-purpose`: the
call resolves as a recoverable error naming the available types, so the model
corrects itself in the same round.

## The listing

The `<system-reminder>` the derived context leads with (`docs/context/context.md`)
gains a third section, so the model reads the roster of types behind the
project's AGENTS.md instructions and the roster of skills:

```
<system-reminder>
Use the following contexts and instructions:

Contents of /work/my-app/AGENTS.md (project instructions, checked into the codebase):

…

The following skills are available for use with the Skill tool:

- terminal-mascot: Design small mascots …

Available agent types for the Agent tool:

- general-purpose: General-purpose agent for researching complex questions … (Tools: *)
- explore: Read-only search agent … (Tools: Bash, Read, Skill, mcp__*, ListMcpResources, ReadMcpResource)
- fork: A copy of you that starts with this whole conversation … (Tools: *)
</system-reminder>
```

One reminder, three sections, any of which may be absent — the wrapper is
`reminder::reminder_message`, the listing sections are `skills::skill_section`
and `subagents::agent_section` over `skills::skill_listing` and
`subagents::agent_listing` (joined by `subagents::listing_sections` into
`App::listings`, the boundary's one render, and wrapped behind the
instructions by `context::context_messages_full`), and both listings are
budgeted the same way (the model's context window × 1%, descriptions trimmed
to an even share before any entry is dropped). `(Tools: …)` is the allowlist
as the file wrote it, or `*` when it was omitted — a type's reach is the
other half of choosing it.

The agent section rides exactly when the `agent` tool does (a real backend
with tools on): a reminder naming a tool the request never carries is the
listing/tool mismatch `skills_offered` exists to prevent. The offline dummy
scripts its agent demo rather than being offered a spec, so it sends no agent
section and every offline context is byte-identical to before.

A **subagent** gets the skills it may load, the secrets its tools can use,
its servers' instructions and the MCP tools its requests leave out for
`toolsearch`, each only when its type's `tools:` reaches them
(`SubagentConfig::briefing_for`, over `subagent_briefing`), and no agent
types: it has no `agent` tool, so naming types to it would be a roster it
cannot use. It gets no AGENTS.md section either, since its instructions
ride its system prompt. That
briefing **leads its context**, ahead of the launch prompt, exactly as the
lead's reminder leads its own: it is standing information about the session,
not an answer to the task, and a roster read after the instruction it should
have informed is a roster read too late. So a subagent opens on

```
system:  {its prompt}
user:    <system-reminder> … </system-reminder>

         {the task from the main agent}
```

and the agent session view's **Ctrl+D shows exactly that** — the briefing is
`SubagentConfig::briefing_for`, one rule read by the launch that sends it and
by `ReplySource::agent_system_reminder`, which the view leads its derived
context with (`App::agent_system_reminder`). A view that showed the task alone
claimed the agent was sent less than it was; two copies of the rule is how one
comes to claim a briefing the agent never got — a type whose `tools:`
withholds `Skill` is briefed with nothing.

It is assembled where a launch is built, so a **chat continuation** — which
resumes a message list that already carries it — never pushes a second copy.

## Plugin agents

An installed plugin's agent files (`docs/extensions/plugins.md`) are types too, named
`{plugin}:{name}` so they never shadow a root's, appended after the walk at
bootstrap and at every rescan. Their `tools:` is translated into this app's
names (`plugins::translate_tools` — `Read`, `Write`, `Edit`, `Bash`, `Skill`
and `mcp__…` names kept, `Glob`/`Grep`/`LS` as `Bash`, a permission rule's
argument dropped, anything without a counterpart left out), and their
`model:` is ignored — a plugin cannot know which models this session can
reach — so they run on the session's model.

## Rescanning

The roots are re-walked at **every turn start**, beside the `SKILL.md`
rescan: an agent file you just added — or one the agent wrote *for* you — is
live on the next turn instead of the next restart. The registry is a shared
handle, so a replaced set is already what the launcher reads; the listing is
re-rendered in the same pass, and a file that stopped parsing reports once
per path (`unreported_errors`, re-seeded each pass so a file fixed and
re-broken reports again).

## Layout

| | |
| --- | --- |
| `src/frontmatter.rs` | the shared `---` frontmatter parse (skills + agents) |
| `src/subagents.rs` | pure: `AgentDefinition`, the parse (`AgentContext` included), `AgentTools::allows`, the listing, the reminder wrapper, `SubagentRegistry` |
| `src/llm/subagent.rs` | boundary: the root walk, the discovery, the sync of the embedded defaults (`sync_builtin_agents`, `docs/extensions/builtin-updates.md`) |
| `prompts/agents/*.md` | the embedded defaults themselves |

`ALTER_ZERO_AGENTS_DIR` relocates the roots. There is no separate on/off
switch: the types *are* the `agent` tool, which the `/settings` **Tools** row
already governs.
