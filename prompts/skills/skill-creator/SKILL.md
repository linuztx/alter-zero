---
name: skill-creator
description: Create a new skill, or edit and improve an existing one. Use when asked to write, add, update or fix a SKILL.md, when a repeated workflow or house style should become a reusable skill, or when a skill never triggers and its description needs work.
---

A skill is a folder holding a `SKILL.md`: YAML frontmatter over a markdown body. Only the description rides in every request, and the body is read when the skill is loaded. So the description decides whether the skill is used, and the body how well it goes.

```markdown
---
name: release-notes
description: Write release notes from merged PRs. Use when writing a changelog, drafting release notes, or summarising what shipped since the last tag.
---

Run `git log --merges --format='%h %s' "$(git describe --tags --abbrev=0)"..HEAD` and group the changes by what a user will notice.

- Put breaking changes first.
- Name the PR on every line, and never invent an entry.
```

Write one for a workflow, house style or API that is reused, specific and hard to guess. Don't write one for a single task, or for what the code, `AGENTS.md` or the model already says.

## Where it goes

Write `<root>/<name>/SKILL.md` by its absolute path. The first root that has a name wins:

1. `.alter-zero/skills`, `.agents/skills`, then `.claude/skills`, in the working directory and each one above it up to the project root (the nearest `.git`).
2. `~/.alter-zero/skills`, `~/.agents/skills`, then `~/.claude/skills`, for every project.

Use the project root's `.alter-zero/skills` for this codebase, `~/.alter-zero/skills` (the parent of this skill's folder) for how the user works everywhere, and `.agents/skills` to share with other agents.

## Frontmatter

- `name`: the folder's name, in lowercase letters, digits and single hyphens.
- `description`: required. In at most 250 characters, say what the skill does, then "Use when" with the words a user would type. "Helps with releases" is never chosen.
- `disable-model-invocation: true`: only the user starts it, with `/<name>`. For a deploy, a release or a message to someone.
- `user-invocable: false`: only the model loads it.
- Anything else, such as `allowed-tools` or `model`, is ignored: a skill is text and widens no permission.

## Body

Write short, direct instructions, not documentation: what to do, in order, with the real commands, paths and wording, and the rules that are easy to get wrong. Cut what the model already knows.

Put long detail, templates and scripts in files beside `SKILL.md`, and say when to read or run each one. A loaded body starts with its folder's path, so relative names resolve. A skill takes no arguments: the words after `/<name>` stay in the user's message.

Read `reference.md` beside this file for the loader's limits, and before putting the skill's own path in a command.

## Changing one

Find it in the roots and edit that copy, because a second copy in another root hides one of the two. Read the whole file, change only what was asked, and keep its `name`. If it never triggers, fix the description. If it triggers and goes wrong, fix the body.

`.alter-zero-builtins.json` in a root lists the built-in skills. An edited one keeps the edit and stops updating, with each new version saved beside it as `<file>.new`: tell the user.

## Check it

Read the file again. Skills are found on every message, so try it on the next one with `/<name>`, `$<name>` or the task itself. `/skills` lists them all, and a toast names a `SKILL.md` that doesn't load and says why.
