# Skills

A skill is a folder of instructions, and sometimes scripts, that the agent
loads when a task calls for it: how to search the web, how your team writes
release notes, how to deploy your service. Only each skill's one-line
description is sent with every request; the full instructions are loaded when
they're needed. Alter Zero reads the same `SKILL.md` format as Claude Code and
Codex.

## The built-in skills

| Skill | What it does | Needs |
| --- | --- | --- |
| `skill-creator` | Helps you write a new skill, or fix one that never triggers | |
| `alter-zero` | Answers questions about Alter Zero from its own docs, and drafts a bug report or feature request for you to check and submit | |
| `web-search` | Searches the web and reads pages through Keenable, with Exa, Parallel, Tavily and Jina Reader as fallbacks | `python3` for the bundled clients; no API key |
| `jina-reader` | Reads web pages and PDFs as Markdown through Jina Reader | `curl` |
| `yt-dlp` | Downloads videos, audio and subtitles | The `yt-dlp` command, and `ffmpeg` for some formats |
| `flaredantic` | Shares a local service on a public URL through Cloudflare, Microsoft Dev Tunnels or Serveo | The `flare` command |
| `imagegen` | Makes and edits images | A ChatGPT sign-in; hidden otherwise |

`$web-search` uses Keenable without a key. Its bundled client needs no MCP
setup and connects only when a search or page read runs. To use Keenable's
[native MCP tools](using-mcp-servers.md#use-keenable-for-web-search) instead,
add the server once; those tools don't need Python.

The fallback providers and `jina-reader` also work without a key. Set
`KEENABLE_API_KEY`, `EXA_API_KEY`, `PARALLEL_API_KEY`, `TAVILY_API_KEY` or
`JINA_API_KEY` for the corresponding provider if you want to use your own
account. A skill that
makes something public, such as `flaredantic`, does exactly that, so check
what you expose.

Ask the agent about Alter Zero itself, such as which key cycles the
permission mode, how to update or how to report a bug, and `alter-zero`
answers from the guides of the version you run. An issue it drafts comes to
you as a link that opens GitHub's form filled in, for you to check and
submit; it files one itself only when you ask.

## Use a skill

Usually you don't need to do anything: the agent picks a skill when your
request matches its description. You see it happen as:

```text
● Skill(web-search)
  ⎿  Successfully loaded skill
```

Once loaded, a skill's instructions stay in the conversation, so a later
request that needs the same skill uses them without loading it again.

To ask for one by name, type `$` in the composer and pick it from the list, or
type its name: `$web-search what changed in the newest Postgres release?`. The
mention stays in your message, and the agent loads that skill before it
starts.

Loading a skill never asks for permission, since it is only instructions.
Anything the instructions then have the agent do, such as running a script,
goes through your [permission mode](permissions-and-safety.md) like any other
command.

## Turn skills on or off

Open `/skills` and type part of a name or description. For example, search
for `PDF` to find `jina-reader`. Use **↑** and **↓** to see each match's
description and the `$name` you can use in a message. The preview sits
beside the list in a wide terminal and below it in a narrow one. In a short
terminal, the preview gives way to the search field and highlighted skill.

Press **Space** or **Enter** to turn the highlighted skill on (✔) or off (◯).
The change is saved immediately for the current directory. The agent can use
the skills you leave enabled. **Esc** clears your search, then closes the
menu when the search is empty.

**Skills** in `/settings` turns them all off for a directory, and
`ALTER_ZERO_SKILLS=0` for a single run.

## Write your own

A skill is a folder holding a `SKILL.md`, whose top block names it and says
when to use it:

```markdown
---
name: release-notes
description: Write release notes for this project from the merged pull requests. Use when asked for release notes, a changelog entry or a summary of what shipped.
---

# Release notes

1. List the pull requests merged since the last tag with `git log --merges`.
2. Group them under Added, Changed and Fixed.
3. Write one plain sentence per change, saying what a user will notice.
```

| Field | |
| --- | --- |
| `description` | **Required.** The only thing the agent sees before choosing, so say what the skill does and when to use it. The list shows its first 250 characters |
| `name` | Optional; defaults to the folder name. Lowercase letters, digits, `_` and single hyphens, at most 64 characters |
| `when_to_use` | Optional; added to the description |

Other fields that Claude Code or Codex skills carry, such as `allowed-tools` or
`model`, are ignored, so those skills load unchanged. A skill can't grant
itself permissions: it's text the agent reads.

Save it where it should apply:

| Folder | Applies to |
| --- | --- |
| `~/.alter-zero/skills/<name>/SKILL.md` | You, in every project |
| `.alter-zero/skills/<name>/SKILL.md` in a repository | That project, for everyone who works on it once it's committed |
| `.agents/skills/` or `.claude/skills/`, in a project or your home folder | The same, using the folders Codex and Claude Code read |

When two skills share a name, the one nearest your working directory wins: a
project's skill beats yours, which is how a project can override a built-in.
Only folders directly inside these locations are read, and skills are picked
up again on every message, so a new or edited skill works on your next
message without a restart.

### Bundle files with a skill

Put scripts, templates and reference documents next to `SKILL.md` and mention
them in the instructions. The agent is told the skill's folder, and
`${ALTER_ZERO_SKILL_DIR}` (or `${CLAUDE_SKILL_DIR}`) in the text is replaced by
it, so a command like this works from any project:

```markdown
Run `python3 ${ALTER_ZERO_SKILL_DIR}/scripts/collect.py` and read its output.
```

That is the only substitution: `$ARGUMENTS` and `$1` reach the agent as
written. Instructions longer than 100 KiB are cut short.

Or ask the agent: `$skill-creator` walks through writing a skill and its
description.

### When a skill doesn't load

A `SKILL.md` that can't be read shows a red message naming the file, such as
``missing field `description` `` or
`missing YAML frontmatter delimited by ---`. The other skills still load. A
skill that loads but never gets used usually needs a clearer description of
when to use it.

## Built-in skills stay current

The built-ins are ordinary files in `~/.alter-zero/skills/`, so you can edit
them. Each launch brings an untouched built-in up to the version of the
release you're running. A built-in you've edited is never overwritten; when a
release changes it, the new version is saved beside yours as `SKILL.md.new` for
you to merge. A deleted built-in comes back at the next launch, so to stop
using one, turn it off in `/skills` instead.

## Skills from plugins

An installed [plugin](using-plugins.md)'s skills and commands appear as
`plugin:name`, and you mention them as `$plugin:name`.

## Related

- [Subagents](using-subagents.md): agents can use skills too, when their
  definition allows the `Skill` tool.
- [Configure Alter Zero](configuration.md#what-a-repository-can-configure):
  everything else a project can carry.
- [docs/extensions/skills.md](../extensions/skills.md): how skills are
  discovered and loaded.
