# Native Windows

The Windows build is an MSVC console application. It runs the same inline
viewport and headless session as Linux and macOS. WSL still runs the Linux
build; it does not use the Windows shell tools.

## Shell contract

- The native tool catalog offers `powershell`, `powershellwait`,
  `powershellkill` and `powershelllist`, not the Bash tools. A `!` command and
  the model's command both run in the current project directory under the
  Windows inbox PowerShell, without profiles or interactive input. Capture
  stdout and stderr as UTF-8 through the existing bounded pipe runner. Preserve
  explicit `exit` codes and the last native program's code; a terminating
  PowerShell error fails the command. A script that handles a native failure
  can use `exit 0` to report success. A `wait: 0`, an
  expiring wait, and Ctrl+B use the same background registry and exit notices
  as Unix. Bash's trailing `&` shortcut does not apply to PowerShell.
- There is no input companion on Windows. A captured command cannot prompt or
  drive a full-screen program. Use a separate terminal for that work. The
  Unix PTY, its prompt detection, and the Bash wire names are unchanged.
- Create Windows children in a Job Object before their code starts. A job
  handle follows the child across a foreground-to-background handoff; cleanup
  stops descendants too, including ones that still hold an output pipe. This
  is process lifetime management, not a sandbox. Windows does not implement
  the Unix INT/TERM grace sequence for captured sessions.
- The permission gate reviews PowerShell as its own dialect. The POSIX
  read-only shortcut and Bash's remembered scopes do not grant permission to
  PowerShell. A PowerShell approval may remember only the exact script in a
  separate per-project list. Existing `Bash` subagent grants can use the native
  shell family; stored tool names remain literal so cross-platform transcript
  and model history replay never reinterprets old Bash scripts.
- MCP stdio servers, plugin Git operations and `/worktree`'s git launch with
  program and argument boundaries intact, not by sending POSIX fragments to PowerShell. Use
  explicitly PowerShell-authored shell hooks on Windows; don't interpret an
  explicitly Bash-authored hook in a different dialect.

## Console contract

On Unix the startup read gets the cursor position and optional graphics and
terminal identity replies. On Windows the console API gives the cursor before
`EventStream` starts, without reading any keys. The same frame writer and
content-anchored viewport paint to a VT-enabled console through Rust's Unicode
stdout, without relying on the console code page. Without a graphics capability
from the environment, images use half blocks. The native input reader does not
negotiate kitty keys or bracketed paste. The console reports a change of focus
without being asked, so the mode a Unix terminal needs for it is not turned on
either (`docs/slash-commands/recap.md`).

Headless runs never enter console modes. Redirected files and pipes are read
through EOF; Windows reports pipes and sockets as the same handle type, so the
Unix idle-socket cutoff does not apply. Ctrl+C and Ctrl+Break during a session
use the same shutdown path as Unix interruptions and return status 130.

## User state

Native Windows uses `%USERPROFILE%` as home and defaults to
`%USERPROFILE%\.alter-zero`. `ALTER_ZERO_CONFIG_DIR` moves user state and
`ALTER_ZERO_ENV_FILE` names an explicit credential store; there is no implicit
working-directory `.env`. Credential files inherit Windows directory access
permissions. The MCP CLI disables console echo while reading a client secret.
Checkpoints are unavailable in the first port; resume and backtrack still work
on the transcript.

## Alternatives and verification

Running the Unix binary in WSL keeps full PTY behavior but does not support
native processes, paths and terminals. Adding a ConPTY tool transport now
would require its own prompt detection, input and process ownership; the Unix
PTY probes cannot simply be reused. The initial native port uses captured
PowerShell and leaves that transport as a separate feature.

The native Windows CI jobs run Clippy, the offline test suite, and rustdoc
on MSVC for x64 and ARM64. To check the shell and console locally, run
`cargo test --test windows_shell` and `cargo run` in a VT-enabled Windows
console. Try `!Write-Output (6 * 7)` (`42`), then `!Start-Sleep -Seconds 30`
and Esc, and `/quit` to verify the terminal is restored. Native tests also
cover redirected headless input, exit codes, and process-tree cleanup. The
existing Unix gate and tmux smoke suite still cover Bash and the Unix viewport.

A command's first cmdlet can be slow on a machine that has hardly used
PowerShell. It looks for the cmdlet by reading the installed modules in the
order of `PSModulePath` until one has it (37 come before the module with
`Set-Content`), and it keeps what it read only when a session stays open some
ten seconds, which a tool call does not. On GitHub's Windows images each call
paid 11 to 30 s for that; 0.3 s with PowerShell 7's few modules first on the
path, or with a record from an earlier session. `tests/headless.rs`, whose
runs start from an empty environment and profile, passes the caller's
`PSModulePath` on for this reason. Sixteen of those searches at once also took
some commands past their own time limit.

The release workflow builds and runs each architecture's MSVC executable
from its ZIP and tests the PowerShell installer against it
(`docs/distribution/release.md`). Windows users can
[run the one-liner](../guides/installation.md#install-on-windows),
[download and verify their ZIP](../guides/installation.md#windows-zips), or
build from source. The daily release notice uses the same command as Unix.
`alter-zero update` and `az update` run the bundled PowerShell installer over
the directory they started from. Updating a ZIP leaves the user's Path
alone. Windows keeps the old executable mapped until exit, so only cleanup
of the backup runs asynchronously (`docs/distribution/update.md`).
`install.sh` and npm packages remain Unix-only.
