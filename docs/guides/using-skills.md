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
| `alter-zero` | Answers questions about Alter Zero from its own docs, helps you write a skill or fix one that never triggers, and drafts a bug report or feature request for you to check and submit | |
| `web-search` | Searches the web and reads pages and PDFs through Keenable, with Exa, Parallel, Tavily and Jina Reader as fallbacks | `python3`; no API key |
| `yt-dlp` | Downloads video, audio, playlists and subtitles from YouTube, TikTok, Instagram, X, SoundCloud and over a thousand other sites | The `yt-dlp` command, and `ffmpeg` for some formats |
| `flaredantic` | Shares a local service on a public URL through Cloudflare, Microsoft Dev Tunnels, Tailscale Funnel, Pinggy, localhost.run, Serveo or bore | The `flare` command, 0.2.0 or newer (`pip install -U flaredantic`) |
| `imagegen` | Makes and edits images | A ChatGPT sign-in; hidden otherwise |

`web-search` asks Keenable first and moves on to the next provider when one is
down, out of free requests or finds nothing. None of them needs a key, and
nothing is contacted until a search or page read runs. Set `KEENABLE_API_KEY`,
`EXA_API_KEY`, `PARALLEL_API_KEY`, `TAVILY_API_KEY` or `JINA_API_KEY` if you
want to use your own account with one. To use Keenable's
[native MCP tools](using-mcp-servers.md#use-keenable-for-web-search) instead,
add the server once; those tools don't need Python.

A skill that makes something public, such as `flaredantic`, does exactly that,
so check what you expose. Quitting Alter Zero doesn't close a tunnel:
`flare stop --all` does.

An MCP server can bring skills of its own, named `server:skill`. They work like the
rest of this page says, except that the agent asks you before it loads one:
[Use a server's skills](using-mcp-servers.md#use-a-servers-skills).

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

### Run a skill by name

Open a message with `/` and the skill's name, then say what you want:

```text
❯ /web-search what changed in the newest Postgres release?
```

The skill is loaded before the agent reads your message. (Claude with
thinking on, through Google Antigravity, is asked to load it first instead, so
that it can go on thinking.) If it can't be loaded, because its file is broken
or a hook refuses it, the turn stops there and says why, and the agent isn't
asked. Press **↑** to get your message back.

In a long task the conversation may be
[compacted](saving-and-resuming.md#keep-a-long-conversation-going) to make
room, which drops the skill's instructions. Alter Zero loads them again before
the agent goes on, so you may see the skill's line a second time.

Typing `/` lists your skills under the built-in commands, each tagged
`[Skill]`. **Enter** or **Tab** on one fills in its name and waits for the
rest of your message; when you've typed the whole name, **Enter** sends it.

It works while a turn runs, in a subagent's view and
[without a screen](scripting-and-ci.md#give-it-input). The `/` has to be the
first character of the message. A built-in command keeps its name, so a skill
of your own called `init` is not `/init`; mention that one with `$`.

### Mention a skill in a sentence

Type `$` anywhere in a message and pick a skill from the list:

```text
❯ Read https://example.com/changelog with $web-search, then update our docs
```

The mention stays in your message, and the agent decides whether to load the
skill. Use `/` when it has to be used, and `$` when you only want to point at
it.

Loading a skill never asks for permission, since it is only instructions.
Anything the instructions then have the agent do, such as running a script,
goes through your [permission mode](permissions-and-safety.md) like any other
command.

## Turn skills on or off

Open `/skills` and type part of a name or description. For example, search
for `PDF` to find `web-search`. Use **↑** and **↓** to see each match's
description and what to type to use it, such as `/web-search`. The preview sits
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
| `disable-model-invocation` | Optional. `true` keeps the skill to you: `/name` starts it, and the agent isn't told it exists. Use it for a deploy, a release or anything else you want to time yourself |
| `user-invocable` | Optional. `false` keeps the skill to the agent: `/` doesn't list it |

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
In one directory, `.alter-zero/skills` is read first, then `.agents/skills`,
then `.claude/skills`. Only folders directly inside these locations are read,
and skills are picked up again on every message, so a new or edited skill works
on your next message without a restart. If `/` doesn't list one you've just
added by hand, open `/skills` once.

### Bundle files with a skill

Put scripts, templates and reference documents next to `SKILL.md` and mention
them in the instructions. The agent is told the skill's folder, and
`${ALTER_ZERO_SKILL_DIR}` (or `${CLAUDE_SKILL_DIR}`) in the text is replaced by
it, so a command like this works from any project:

```markdown
Run `python3 ${ALTER_ZERO_SKILL_DIR}/scripts/collect.py` and read its output.
```

That is the only substitution: `$ARGUMENTS` and `$1` reach the agent as
written. What you type after `/name` stays in your message, where the agent
reads it with the instructions. Instructions longer than 100 KiB are cut
short.

### Have the agent write it

Say what the skill should do and when to use it:

```text
❯ Create a skill that writes our release notes the way CHANGELOG.md does
```

The built-in `alter-zero` skill has the agent follow this page. To be sure it's
used, open the message with `/alter-zero`.

### When a skill doesn't load

A `SKILL.md` that can't be read shows a red message naming the file, such as
``missing field `description` `` or
`missing YAML frontmatter delimited by ---`. Its `/name` stops with the same
reason until you fix it. The other skills still load. A skill that loads but
never gets used usually needs a clearer description of when to use it.

## Built-in skills stay current

The built-ins are ordinary files in `~/.alter-zero/skills/`, so you can edit
them. Each launch brings an untouched built-in up to the version of the
release you're running. A built-in you've edited is never overwritten; when a
release changes it, the new version is saved beside yours as `SKILL.md.new` for
you to merge. A deleted built-in comes back at the next launch, so to stop
using one, turn it off in `/skills` instead. One that a release drops is removed,
unless you've edited it.

## Skills from plugins

An installed [plugin](using-plugins.md)'s skills and commands appear as
`plugin:name`: `/plugin:name` runs one and `$plugin:name` mentions it. Typing
`/` and the part after the colon finds it too.

## Related

- [Subagents](using-subagents.md): agents can use skills too, when their
  definition allows the `Skill` tool.
- [Configure Alter Zero](configuration.md#what-a-repository-can-configure):
  everything else a project can carry.
- [docs/extensions/skills.md](../extensions/skills.md): how skills are
  discovered and loaded.
- [docs/input/slash-skills.md](../input/slash-skills.md): what happens when
  a message starts one.
