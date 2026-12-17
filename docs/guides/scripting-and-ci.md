# Scripting and CI

`alter-zero -p` (print mode) answers one prompt with no screen: the answer goes
to stdout, problems to stderr, and the exit status says how it went. Use it
from a script, a cron job, a Git hook or a CI step. Scripts call it by its
full name, which every install has: on a CI runner `az` is often the Azure
CLI, which GitHub's hosted runners include.

```bash
alter-zero -p "Summarize what this repository does in three sentences"
git diff origin/main | alter-zero -p "Review this diff; list real bugs only"
alter-zero -p --output-format json "Run the tests and explain any failure" > result.json
```

A print-mode run is a full agent turn: the agent reads files, runs commands and
edits code as it would in the app, within the permission mode
([below](#permissions-in-headless-runs)). Nobody can answer a question or a
prompt, so anything that would ask is refused instead.

## Connect a model first

Print mode never falls back to the offline demo. With no model configured it
stops at once, with exit status 1:

```text
alter-zero: no model is configured: sign in and pick one with /login and /model in an interactive session, or set ALTER_ZERO_PROVIDER, ALTER_ZERO_MODEL and the provider's key (ALTER_ZERO_DUMMY=1 runs the offline demo)
```

On your own machine, the sign-ins saved by `/login` and the model you picked
with `/model` for that directory are used as they are. On a CI runner or a
server, set the provider, the model and its key in the environment; there is
no `--model` flag:

```bash
export ALTER_ZERO_PROVIDER=openrouter
export ALTER_ZERO_MODEL="your-model-id"
export OPENROUTER_API_KEY="your-api-key"
```

[Connect a model](connecting-models.md#connect-with-environment-variables)
lists every provider's id and key variable.

## Give it input

The prompt is the one argument after the flags. Anything piped in is added
after it:

| Prompt argument | stdin | The model receives |
| --- | --- | --- |
| Given | Your terminal | The prompt |
| Given | A file or a pipe | The prompt, then the input inside a `<stdin>` block |
| None, or `-` | A file or a pipe | The input alone |
| `-` | Your terminal | What you type, until Ctrl+D (Ctrl+Z then Enter on Windows) |

```bash
./slow-tests.sh 2>&1 | alter-zero -p "Summarize the failures"
alter-zero -p < task.md
```

Piped input is read to its end, up to 8 MiB; for anything larger, save it to a
file and name the file in the prompt. On Unix, if stdin is a socket that
stays silent for three seconds, the run goes on without it. On Windows,
redirected stdin is read through EOF; make sure a job runner closes the
input pipe when it has no more data. With a Unix shell, `< /dev/null`
provides empty input.

## Choose the output

| `--output-format` | stdout carries |
| --- | --- |
| `text` (the default) | The agent's final answer. On failure, nothing; the error goes to stderr |
| `json` | One JSON object when the run ends |
| `stream-json` | One JSON object per line as the run progresses, ending with the same result object |

The `json` result looks like this:

```json
{"type":"result","subtype":"success","is_error":false,"result":"All 214 tests pass.","session_id":"18ed75e5445e79da-3468","model":"your-model-id","num_turns":4,"duration_ms":48210,"usage":{"input_tokens":51234,"output_tokens":1873,"cached_input_tokens":40960,"cache_write_input_tokens":0},"permission_denials":[]}
```

| Field | Meaning |
| --- | --- |
| `subtype` | `success`, `error_max_turns`, `error_during_execution` or `error_interrupted` |
| `is_error` | `false` only for `success` |
| `result` | The final answer; empty when the run didn't succeed |
| `error` | The reason, when there is one |
| `session_id` | The conversation's id, for `--resume` |
| `num_turns` | How many replies the model made |
| `usage` | Tokens as your provider reported them, subagents included |
| `permission_denials` | Each call that was refused because it needed approval |

`stream-json` starts with a `session.started` event, then sends an
`item.completed` event for each message, tool call, reasoning block, subagent
summary and compaction, a `turn.completed` or `turn.failed` per turn, and the
`result` last. Nothing printed is ever taken back, so a consumer can act on
each line as it arrives.

`--verbose` adds a readable log of each step to stderr in any format, ending
with a line such as `Done in 1m 12s · 5 model replies · 48k tokens (31k
cached)`.

## Check the exit status

| Status | Meaning |
| --- | --- |
| `0` | The run finished |
| `1` | It failed: a provider error, a hook that blocked the prompt, `--max-turns` ran out, no model configured, nothing to continue, an unknown session id, a conversation open in another app, or a directory or file it couldn't read |
| `2` | A mistake in the command line |
| `130` | Stopped by SIGINT (Unix) or Ctrl+C / Ctrl+Break (Windows) |
| `143` | Stopped by SIGTERM (Unix) |

A refused tool call doesn't fail the run: the run still exits `0`, and the call
is listed in `permission_denials` and on stderr. Check that list if your job
should fail when something was refused.

## Permissions in headless runs

The run starts in `--permission-mode` if you pass one, else
`ALTER_ZERO_PERMISSION_MODE`, else the mode saved for the directory, else
`auto`. Wherever the app would show a prompt, the call is refused, and the
model is told it didn't run and not to work around it.

| Mode | Runs | Refused |
| --- | --- | --- |
| `master` | File changes, commands, MCP and single-provider web calls | Web calls with multiple providers and no saved approval |
| `auto` | File changes, read-only commands, and commands, MCP and single-provider web calls the reviewer allows | What the reviewer refuses, plus web calls with multiple providers and no saved approval |
| `edit` | File changes | Commands, MCP and native web calls without a rule |
| `manual` | Only what a rule allows | Every file change, command, MCP and native web call without a rule, even read-only ones like `git diff` |

The [default web tools](configuration.md#web-search-and-page-retrieval)
list Keenable followed by Exa. Before using them in a script, approve each tool
interactively with **2** in the same directory. That saves your consent
for the exact list and order. Without it, even `master` refuses the call
before contacting the first provider. To use a single provider, set
`providers = ["keenable"]` under both web sections in `tools.toml`.

Some practical consequences:

- Always pass `--permission-mode` in a script. Otherwise the run uses whatever
  mode was last chosen interactively in that directory.
- For a read-only job such as a review, use `--permission-mode manual` and pipe
  the material in, since even `git diff` is refused.
- Rules you saved in the app with "don't ask again" apply here too, so you can
  allow a project's test command once interactively and then run unattended.
- To withhold native web access for one job, set `ALTER_ZERO_WEBSEARCH=0`
  and `ALTER_ZERO_WEBFETCH=0`. Shell commands and MCP tools still have
  their own permissions.
- Hooks and project MCP servers that you haven't trusted stay off, with a note
  on stderr. Run `alter-zero` once in that directory to review them. Servers in
  your own `~/.alter-zero/mcp.json` need no review and do run.
- `ALTER_ZERO_PERMISSIONS=0` removes the permission gate. Calls to web tools
  with multiple providers are then refused, even with a saved approval.
  Other calls skip permission checks. Use only in a disposable environment.

## Limit the run

- `--max-turns <N>` stops after N replies from the model, ending with
  `error_max_turns` and exit status 1. Subagents' replies don't count.
- The run ends when the agent is done. Background subagents are waited for, up
  to ten minutes (set `ALTER_ZERO_HEADLESS_AGENT_WAIT_SECS`); background shells
  are stopped. Either is reported on stderr.

## Continue a conversation

Every print-mode run is saved like any other conversation. Continue the newest
one in the directory with `-c`, or a particular one by its id:

```bash
alter-zero -p -c "Run the suite again and compare with last night"
alter-zero -p --resume 18ed75e5445e79da-3468 "Now write the changelog entry"
```

`-c` fails with `No conversation found to continue in <dir>` when there is
nothing to continue, so leave it off the first run. Unlike the app, print mode
doesn't restore the working tree from checkpoints when it resumes.

A conversation that is still open in the app somewhere else can't be continued
until that app lets it go: it quits, or moves on with `/clear` or `/resume`.
The run stops with exit status 1 before it reads or writes the conversation,
and names it by the id `--resume` takes:

```text
alter-zero: This conversation is open in another app (session 18ed75e5445e79da-3468). Close it there and try again.
```

## Change the instructions

- `--append-system-prompt "<text>"` (or `--append-system-prompt-file <path>`)
  adds to the built-in system prompt for this run.
- `--system-prompt "<text>"` (or `--system-prompt-file <path>`) replaces it.

```bash
alter-zero -p --system-prompt "You write commit messages. Reply with the message alone." "$(git diff --cached)"
```

`-C <dir>` runs as if started in that directory, for `--continue` and the
prompt files too.

## In CI

A GitHub Actions step that reviews a pull request's diff. The workflow syntax
and its `secrets` and `vars` belong to GitHub; the Alter Zero parts are the
install line, the environment and the flags:

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- name: Install Alter Zero
  run: |
    curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh
    echo "$HOME/.local/bin" >> "$GITHUB_PATH"
- name: Review the diff
  env:
    ALTER_ZERO_PROVIDER: openrouter
    ALTER_ZERO_MODEL: ${{ vars.ALTER_ZERO_MODEL }}
    OPENROUTER_API_KEY: ${{ secrets.OPENROUTER_API_KEY }}
  run: |
    git diff origin/main | alter-zero -p --permission-mode manual --max-turns 20 \
      --output-format json "Review this diff; list real bugs only" > review.json
    jq -r .result review.json
```

The step fails if Alter Zero exits non-zero. No update check or telemetry is
sent from print mode, and no startup review appears.

## From cron

```text
15 3 * * * $HOME/.local/bin/alter-zero -p -C $HOME/proj --permission-mode edit --max-turns 40 "Run the test suite and summarize the failures" < /dev/null > $HOME/reports/nightly.md 2> $HOME/reports/nightly.err
```

Cron runs with a minimal environment, so give the full path to `alter-zero`. A
key saved with `/login` and the model chosen for that directory are picked up
from `~/.alter-zero/`.

Starting the full app without a terminal fails and tells you to use print
mode:

```text
error: could not start the interface: No such device or address (os error 6)
It needs a terminal; to run without one (cron, CI, a script), use print mode:
alter-zero -p "your prompt"
```

## What print mode leaves out

No update check, telemetry or herdr status is sent, prompts aren't added to
your input history, the startup review doesn't appear, and the agent can't ask
you questions.

## Related

- [Permissions and safety](permissions-and-safety.md): rules, and what the
  reviewer allows.
- [Connect a model](connecting-models.md#connect-with-environment-variables):
  provider ids and key variables.
- [docs/cli/headless.md](../cli/headless.md): how print mode is built.
