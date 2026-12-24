# Loader reference

What the skill loader replaces, and its limits. This file is read, not loaded,
so the tokens below reach you as they are written.

## The skill's own directory

| Token in a `SKILL.md` | Becomes |
| --- | --- |
| `${ALTER_ZERO_SKILL_DIR}` | the absolute path of the skill's folder |
| `${CLAUDE_SKILL_DIR}` | the same path, for skills written for Claude Code |

Use one only inside a command the model will run, such as
`python3 "${ALTER_ZERO_SKILL_DIR}/check.py"`. Everywhere else a relative path is
enough, since a loaded body starts with `Base directory for this skill: <path>`.

They are replaced everywhere in a body, in its prose and its examples too. A
skill that has to show one of them must do it in a file beside `SKILL.md`, as
this one does.

Outside a plugin nothing else is replaced: `$ARGUMENTS`, `$1` and the rest reach
the model as written. Nothing runs when a skill loads.

## Limits

| What | Limit | Past it |
| --- | --- | --- |
| `description` | 250 characters | cut with a `…` |
| All descriptions together | about 1% of the model's context window | cut to an even share, then names only |
| Body | 100 KiB | cut, with a marker at the end |
| `name` | 64 characters | the skill is refused |

A `SKILL.md` without its two `---` lines, without a `description`, or with a
name the loader refuses doesn't load, and a toast names the file and the
reason. When two skills share a name, only the first one found is used: rename
one of them.
