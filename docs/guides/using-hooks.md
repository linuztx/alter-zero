# Hooks

A hook is a command of yours that runs when something happens in a session:
before a tool call, after one, when you send a message, when a session starts.
A hook can block a call, allow it without a prompt, rewrite its input, or give
the agent extra context. Use hooks for rules that must always hold, such as
"never run `rm -rf`", or chores that should always happen, such as formatting
every file the agent writes.

Hooks run shell commands on their own, so none of them runs until you've
trusted it.

## Where hooks are configured

| File | For |
| --- | --- |
| `~/.alter-zero/hooks.json` | Your own hooks, in every project |
| `.alter-zero/hooks.json` at a repository's root | That project's hooks, shared with everyone who works on it |
| An installed plugin | Hooks that come with it |

All of them apply together: a project's hooks run after yours. The files are
read when Alter Zero starts, so restart it after editing one. The format is
Claude Code's, but only the `hooks` object: a whole `settings.json` doesn't
load, because the file may hold nothing but `hooks` and an optional
`description`.

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "bash",
        "hooks": [
          { "type": "command", "command": "sh \"$HOME/.alter-zero/hooks/no-rm-rf.sh\"", "timeout": 10 }
        ]
      }
    ]
  }
}
```

Under each event is a list of groups. Each group has a `matcher`, which says
which calls it applies to, and the `hooks` to run. Each hook has the `command`
to run and an optional `timeout` in seconds, 600 by default.

## Trust a hook

The next time Alter Zero starts, it lists each new or changed hook with the
full command it would run:

```text
  2 new hooks found
  Hooks run shell commands on their own whenever their event fires, outside the permission prompt.
  Only hooks you trust will run.
  User · ~/.alter-zero/hooks.json
  ❯ [✔] PreToolUse · bash
        sh "$HOME/.alter-zero/hooks/no-rm-rf.sh"
    [✔] SessionStart · startup|resume
        sh "$HOME/.alter-zero/hooks/session-context.sh"
    Trust selected and continue
    Continue without trusting
```

**Space** selects or deselects a hook and **Enter** trusts the selected ones.
A hook you don't trust doesn't run, and you're asked again next time. Trust
covers the command exactly as written: change it and you're asked again.
Trust doesn't cover a script the command runs, though, so a trusted
`./format.sh` stays trusted when the script changes.

`/hooks` lists every event and its hooks. Open a hook and press **Enter** to
trust it or stop trusting it. To add or change hooks, edit the file.

## Events

| Event | Runs | The hook can |
| --- | --- | --- |
| `PreToolUse` | Before each tool call, before its permission check | Block the call, allow it without a prompt, force a prompt, rewrite its input, or add context |
| `PermissionRequest` | When a call would otherwise go to the `auto` mode reviewer or ask you | Allow or deny it |
| `PostToolUse` | After a call succeeds | Add feedback or context after the output |
| `PostToolUseFailure` | After a call fails | The same |
| `UserPromptSubmit` | When you send a message | Block it, putting your text back in the composer, or add context |
| `SessionStart` | When a session starts (`startup`), resumes (`resume`) or is cleared (`clear`) | Add context |
| `SessionEnd` | When a session ends | Nothing; it gets two seconds to clean up |
| `Stop` | When the agent finishes an answer | Make it keep going, with your reason as feedback |
| `StopFailure` | When a turn ends on an error | Nothing; useful for alerts |
| `SubagentStart`, `SubagentStop` | When a subagent starts or finishes | Add context, or make it keep going |
| `PreCompact` | Before the conversation is summarized | Add instructions for the summary |
| `PostCompact` | After the summary is in place | Nothing |
| `Notification` | When an approval prompt appears on screen | Nothing; useful for alerts |

`Notification` is for prompts that wait for you. In
[persistent mode](connecting-models.md#keep-it-on-a-long-running-task) the agent
can also send you a message and go on working: a `PostToolUse` hook with the
matcher `SendUserMessage` runs then, with the text in `.tool_input.message`.

## Matchers

A `matcher` picks the calls a group applies to: a tool name for the tool
events, the source for `SessionStart` (`startup`, `resume`, `clear`), the
agent type for the subagent events, and `manual` or `auto` for the compaction
events.

- Leave it out, or use `*`, to match everything.
- Names separated by `|`, such as `write|edit`, match any of them exactly.
  Don't put spaces around the `|`.
- Anything else is a regular expression, matched anywhere in the name:
  `^mcp__github__` matches every tool of the `github` MCP server.

Tool names are Alter Zero's own: `bash`, `read`, `write`, `edit`, `agent`,
`skill`, and `mcp__<server>__<tool>`. Claude Code's spellings, such as `Bash`,
`Write` and `Task`, match too. Reading an MCP server's resource is
`readmcpresource`, or `ReadMcpResourceTool`.

## What a hook receives and returns

A hook runs in the session's working directory. On Unix, shell hooks run with
`sh -c`. On native Windows, use `"shell": "powershell"` for a PowerShell script
or use `"command": "program.exe", "args": [...]` to run a native executable
without a shell. Include `"args": []` for an executable with no arguments.
A Bash or unmarked shell hook is not translated, and a matching pre-tool guard
in that form reports that it could not run. Rewrite the guard in PowerShell or
move its logic into a native executable, then review the new handler before
relying on it on Windows. A `PermissionRequest` hook that gives no verdict
still falls through to the normal permission check; it does not deny the call.

Every handler receives a UTF-8 JSON description of the event on standard input.
In PowerShell, read it with `[Console]::In.ReadToEnd() | ConvertFrom-Json`.
For example, a hook could receive:

```json
{
  "session_id": "18ed75c49fd574ee-28d6",
  "transcript_path": "/home/you/.alter-zero/sessions/2026/12/02/rollout-….jsonl",
  "cwd": "/home/you/app",
  "model": "your-model-id",
  "permission_mode": "auto",
  "hook_event_name": "PreToolUse",
  "tool_name": "bash",
  "tool_input": { "command": "rm -rf build/", "description": "Clean the build" },
  "tool_use_id": "call_1"
}
```

`tool_input` holds the call's arguments: `command` for `bash`; `file_path`,
`content`, `old_string` and `new_string` for the file tools; `name` for
`skill` (`skill` in calls that use its older spelling). Calls a subagent
makes also carry `agent_id` and `agent_type`. `ALTER_ZERO_PROJECT_DIR` (and
`CLAUDE_PROJECT_DIR`) in the hook's environment is the repository's root.

The exit status is the answer:

| Exit status | Meaning |
| --- | --- |
| `0` | Carry on. Output starting with `{` is read as a JSON answer (below). Other output becomes context for `UserPromptSubmit`, `SessionStart`, `SubagentStart` and `PreCompact`, and is ignored elsewhere |
| `2` | Block. What the hook printed on standard error is the reason, shown to you and to the agent |
| Anything else | The hook failed. You see the error, and the call carries on |

A JSON answer can say more:

| Field | Effect |
| --- | --- |
| `hookSpecificOutput.permissionDecision` | `"allow"`, `"ask"` or `"deny"`, with `permissionDecisionReason` (`PreToolUse`) |
| `hookSpecificOutput.updatedInput` | New arguments for the call, replacing all of the old ones (`PreToolUse`) |
| `hookSpecificOutput.additionalContext` | Text added to what the agent reads |
| `decision: "block"` with `reason` | Block, like exit `2` |
| `continue: false` | Stop the agent (`Stop`, `SubagentStop`) or the prompt (`UserPromptSubmit`) |
| `systemMessage` | A line shown to you |

When several hooks answer the same event, any block wins, and among
permission answers `deny` beats `ask`, which beats `allow`.

`"ask"` works for every tool, those that never ask by themselves too, such as
`Read`, and in every permission mode. The one exception is starting a subagent
(`Task`): a hook can only block that.

When you [run a skill by name](using-skills.md#run-a-skill-by-name), blocking
its `skill` call stops the turn: the agent isn't asked to go on without it.

A hook that runs past its timeout is stopped and the call carries on, and
**Esc** stops a running hook along with the turn. Hooks run one at a time, in
the order they're listed.

## Three examples

Each uses `jq` to read the input. Save the scripts, add the JSON to a
`hooks.json`, restart Alter Zero and trust the hooks when asked.

**Block recursive force-deletes.** In `~/.alter-zero/hooks.json`, use the
`PreToolUse` group shown [at the top of this page](#where-hooks-are-configured),
and save this as `~/.alter-zero/hooks/no-rm-rf.sh`:

```sh
#!/bin/sh
# Refuse recursive force-deletes. The tool call arrives on stdin as JSON.
command -v jq >/dev/null 2>&1 || { echo "no-rm-rf: jq is not installed" >&2; exit 2; }
cmd=$(jq -r '.tool_input.command // empty')
case "$cmd" in
  *"rm -rf"*|*"rm -fr"*)
    echo "Recursive force-delete is blocked. Remove specific paths instead." >&2
    exit 2 ;;
esac
exit 0
```

A blocked call shows in red as
`Blocked by PreToolUse hook: Recursive force-delete is blocked. …`, with the
hook and its file, and the agent is told not to retry it. The `jq` check makes
the hook refuse rather than wave everything through when `jq` is missing.

**Format each file the agent writes.** In a repository's
`.alter-zero/hooks.json`:

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "write|edit",
        "hooks": [
          { "type": "command", "command": "sh \"$ALTER_ZERO_PROJECT_DIR/.alter-zero/hooks/format.sh\"", "timeout": 60 }
        ]
      }
    ]
  }
}
```

And `.alter-zero/hooks/format.sh`:

```sh
#!/bin/sh
# Format the file a write or edit just changed, quietly.
path=$(jq -r '.tool_input.file_path // .tool_input.path // empty')
[ -n "$path" ] || exit 0
case "$path" in
  *.rs) rustfmt "$path" >/dev/null 2>&1 ;;
  *.go) gofmt -w "$path" >/dev/null 2>&1 ;;
esac
exit 0
```

A hook that exits `0` without output stays invisible.

**Tell the agent about the repository at startup.** In
`~/.alter-zero/hooks.json`:

```json
{
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|resume",
        "hooks": [
          { "type": "command", "command": "sh \"$HOME/.alter-zero/hooks/session-context.sh\"", "timeout": 10 }
        ]
      }
    ]
  }
}
```

And `~/.alter-zero/hooks/session-context.sh`:

```sh
#!/bin/sh
# Whatever this prints becomes context for the agent's first turn.
cd "$ALTER_ZERO_PROJECT_DIR" || exit 0
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || exit 0
echo "Current branch: $(git branch --show-current)"
echo "Uncommitted changes:"
git status --short
```

The conversation shows `● Ran 1 SessionStart hook`, and **Ctrl+O** shows what
it added. Add `clear` to the matcher to run it after `/clear` too.

## Coming from Claude Code

Claude Code hooks mostly work as they are, with these differences:

- The configuration lives in `hooks.json`, not `.claude/settings.json`, and
  every hook has to be trusted once.
- `tool_name` in the input is lowercase (`bash`, `write`), so a script that
  checks for `"Bash"` should accept `"bash"` too. Matchers accept both.
- Exit `2` blocks even when the hook also prints JSON, and output that starts
  with `{` but isn't valid JSON is reported as an error.
- Hooks run one at a time, and a `PostToolUse` block keeps the tool's output,
  adding the feedback after it.
- Handlers of type `prompt`, `agent` or `mcp_tool`, and `if` conditions are
  skipped with a warning. PowerShell hooks run on Windows only. `async` hooks
  run in order with the rest.

## Turn hooks off

- **Hooks** in `/settings`, for the current directory.
- `ALTER_ZERO_HOOKS=0`, for one run.
- `ALTER_ZERO_PROJECT_CONFIG=0` ignores a project's hooks (and MCP servers).

If a `hooks.json` has a mistake, Alter Zero says so in red when it starts,
naming the file, and runs no hooks from it.

The offline demo runs no hooks; connect a model to try them.

## Related

- [Permissions and safety](permissions-and-safety.md): where hooks sit next to
  permission modes and rules.
- [docs/extensions/hooks.md](../extensions/hooks.md): the full input and output
  contract, and how hooks are built.
