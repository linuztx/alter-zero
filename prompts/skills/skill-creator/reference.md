# Loader reference

You read this file as it is written. A loaded body is not: the loader replaces the tokens below everywhere in it, code fences and examples included, which is why they are documented here and not in `SKILL.md`.

## The skill's own directory

| Token | Becomes |
|---|---|
| `${ALTER_ZERO_SKILL_DIR}` | the absolute path of the folder holding this `SKILL.md` |
| `${CLAUDE_SKILL_DIR}` | the same path, for skills written for Claude Code |

Use one only where a command needs the path, as in `python3 "${ALTER_ZERO_SKILL_DIR}/check.py"`. A relative name such as `reference.md` needs none, because every loaded body starts with `Base directory for this skill: <path>`.

To show a token literally, put that part in a file beside `SKILL.md`, like this one, and have the body say when to read it.

Nothing else is replaced: `$ARGUMENTS` and `$1` are ordinary text. A value that changes from run to run comes from the user's message. `/review main` leaves `main` there, so have the body say what to look for and what to do without it.

## Limits

| What | Limit | Past it |
|---|---|---|
| `description` | 250 characters | cut with `…` in the listing |
| The whole listing | about 1% of the model's context window | descriptions are cut evenly, then only names are left |
| Body | 100 KiB | cut, with a marker |
| `name` | 64 characters, `^[a-z0-9]+(-[a-z0-9]+)*$` | the skill is refused |

## When a skill doesn't work

- **It isn't listed:** the `---` lines or the `description` are missing, or the name is invalid. A toast names the file and the reason. If another root has the same name, the first root wins: rename one.
- **It never triggers:** the model chooses from the description alone, so fix that, not the body.
