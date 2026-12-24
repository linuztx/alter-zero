---
name: skill-creator
description: Create a new skill, or edit and improve an existing one. Use when asked to write, add, update or fix a SKILL.md, when a repeated workflow or house style should become a reusable skill, or when a skill never triggers.
---

A skill is a folder with a `SKILL.md` in it: YAML frontmatter over a markdown body. Every request carries its description, and the body arrives only when the skill loads. So the description decides whether the skill is ever used, and the body decides how well it goes. A whole one:

```markdown
---
name: release-notes
description: Write this project's release notes from what was merged. Use when drafting release notes, updating the changelog, or summarising what shipped since the last tag.
---

List the changes with `git log --merges --format='%h %s' "$(git describe --tags --abbrev=0)"..HEAD`, and group them by what a user will notice.

- Put breaking changes first, each with what to do about it.
- Name the pull request on every line. Never invent an entry.
```

Write one for something reusable, specific and hard to guess: a workflow, a house style, an API, a checklist. Don't write one for a single task, for what the code or `AGENTS.md` already says, or for advice any model follows anyway.

## Where it goes

Write `<root>/<name>/SKILL.md`, by its absolute path:

| For this project | For every project | Also read by |
| --- | --- | --- |
| `.alter-zero/skills` | `~/.alter-zero/skills` | |
| `.agents/skills` | `~/.agents/skills` | Codex and other agents |
| `.claude/skills` | `~/.claude/skills` | Claude Code |

Use `.alter-zero/skills` at the project root for a skill about this codebase, and the personal one for how the user works everywhere; ask only when it could be either. The personal folder can be moved, so take it from the `Base directory` line above: it is this skill's parent folder.

Project folders are read in that order, in every directory from the cwd up to the project root (the nearest `.git`), nearest first, and the personal ones after them. The first skill found with a name is the one used.

## The frontmatter

- `name`: the same as the folder. Lowercase letters, digits and underscores, joined by single hyphens, 64 characters at most.
- `description`: required, and cut past 250 characters. Say what the skill does, then "Use when" and the words a user would type. `Helps with releases.` never triggers.
- `disable-model-invocation: true`: only the user can start it, by sending `/<name>`. For a deploy, a release or a message to someone.
- `user-invocable: false`: only the model loads it, and `/` doesn't list it.
- Other keys are ignored, `allowed-tools` and `model` too: a skill can't widen permissions or choose a model. Only Claude Code's `when_to_use` counts, as more description.

## The body

It is a prompt, read in the middle of a task. Keep it short:

- What to do, in order, with the real commands, paths and names.
- The rules that are easy to get wrong, and the exact wording where it matters.
- Nothing the model already knows: no persona, no preamble, no motivation.

Put long detail, templates and scripts in files beside `SKILL.md`, and say when to use each one: "Read `schema.md` in this skill's directory before editing a table." Relative paths resolve, because a loaded body starts with its base directory. There are no arguments: what the user types after `/<name>` stays in their message, so say what to look for there.

To put the skill's own directory inside a command, read `reference.md` in this skill's directory first. It has the token for it, which can't be written here: the loader would replace it.

## Check it

Read the file back. The skill is there from the user's next message, without a restart: `/skills` lists it, a message that opens with `/<name>` always loads it, and `$<name>` anywhere in one points at it. When the file doesn't parse, a toast on the user's screen says why.

## Changing a skill

- Search every folder above for `<name>/SKILL.md` and edit the one there is. Of two copies, one is never used.
- Read all of it, change only what was asked, and keep the `name`.
- If it never triggers, fix the description. If it triggers and does the wrong thing, fix the body.
- A built-in skill, one listed in `.alter-zero-builtins.json` in the personal folder, stops updating once it is edited: each release's version is saved beside it as `<file>.new`. Tell the user.
