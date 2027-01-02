# Troubleshooting

Fixes for the problems people run into most, grouped by where they show up.
Quoted messages are what Alter Zero prints, so searching this page for a
message's words is the quickest way in.

## See what isn't working

When something you set up isn't working, such as an MCP server that needs a
sign-in, a config file with a typo or a model with no key, Alter Zero says so
once in the conversation and counts it in the footer until it's fixed:

```
● 2 things need attention · /warnings
  ⎿  ✘ hooks.json doesn't parse, so your hooks are off
     ⚠ linear needs a sign-in · /mcp
```

`/warnings` lists what is still wrong. You can also press **↓** on an empty
composer and **Enter** on the `⚠ 2 warnings` in the footer. The highlighted one
says what it costs you and how to fix it, and **Enter** opens the page that
fixes it, or copies the path of the file to edit. A warning goes away by itself
once its cause is fixed. A few files are read only when Alter Zero starts: once
one of them is fixed, its warning says to restart, and stays until you do.

## Installing and updating

### command not found after installing

On Windows, the [PowerShell installer](installation.md#install-on-windows)
updates PATH in the shell where you ran it. If another terminal is still
using its old PATH, close it and start it again from the Start menu. Run
`Get-Command alter-zero` to see which copy PowerShell finds. If an older copy
comes first, remove it or run the new executable directly with
`& "$env:LOCALAPPDATA\AlterZero\bin\alter-zero.exe"`.

On Linux or macOS, the installer prints the PATH line to add for your shell.
For bash on Linux it is:

```bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
```

Use `~/.zshrc` for zsh or `~/.bash_profile` for bash on macOS, and
`fish_add_path ~/.local/bin` in fish. Then open a new terminal. For an npm
install, the directory is npm's global `bin` folder (`npm prefix -g` shows
where it is).

### `az` isn't found, or starts another program

Only the install scripts add `az`, and only where no other program answers to
that name: npm, the AUR, `cargo install` and an archive or ZIP you unpack
yourself give you `alter-zero` alone. Start Alter Zero with `alter-zero`, which every install has, or add the
link yourself ([The `az` command](installation.md#the-az-command)). If `az`
starts the Azure CLI, the script found it there, or ahead of the link on your
`PATH`, and told you so: keep using `alter-zero`.

### `az` starts Alter Zero, not the Azure CLI

The Azure CLI was installed after Alter Zero, and the `az` link comes first on
your `PATH`. Remove the link, and `az` is the Azure CLI's again:

```bash
rm ~/.local/bin/az
```

Use the directory you installed to if it isn't `~/.local/bin`. The next
`alter-zero update` finds the Azure CLI's `az` and leaves it alone, so the
link doesn't come back. Until you remove it, the installer reminds you which
`az` the link hides each time it runs.

On Windows, delete `az.exe` from `%LOCALAPPDATA%\AlterZero\bin`. The next
install finds the other `az` and leaves it alone too.

### The installer stops

| Message | What to do |
| --- | --- |
| `This installer does not run on native Windows` | [Use the PowerShell installer](installation.md#install-on-windows), or run the shell installer inside WSL |
| `Could not download alter-zero-…-pc-windows-msvc.zip` | Check that the release includes a ZIP for your Windows architecture (x64 or ARM64). Older releases may not have one |
| `Could not create SSL/TLS secure channel` | The installer needs an HTTPS connection to GitHub with TLS 1.2 or newer. Check your Windows TLS settings or [download the ZIP in your browser](installation.md#windows-zips) |
| `this Linux uses musl, and the release build needs glibc` | [Build from source](installation.md#build-from-source) |
| `glibc 2.NN is older than the 2.35 the release build needs` | Build from source, or use a newer distribution |
| `no SHA-256 tool found` | Install `sha256sum`, `shasum` or `openssl` |
| `neither curl nor wget is installed` | Install one of them |
| `could not reach …/releases/latest` | Check the connection; to skip that lookup, pin a release with `ALTER_ZERO_VERSION=v0.21.0` |
| `checksum mismatch for …` | Run it again. If it repeats, don't install: the download was damaged or tampered with |
| `… is not writable` | Choose a directory you own with `ALTER_ZERO_INSTALL_DIR`, or run the script as root |


### npm says the platform package is missing

If `alter-zero` reports that `@linuztx/alter-zero-<platform>` is not installed,
npm skipped it because optional dependencies were turned off
(`--omit=optional`). Run `npm install -g @linuztx/alter-zero` again without
that option.

### macOS won't open a binary you downloaded

Files downloaded through a browser are quarantined by macOS, and Alter Zero's
binaries aren't notarized. Install with the script or npm instead, or clear
the flag on the file you extracted:

```bash
xattr -d com.apple.quarantine ~/.local/bin/alter-zero
```

### `alter-zero update` refuses or fails

| Message | What to do |
| --- | --- |
| `self-update is not available on native Windows` | This build predates Windows updates. [Upgrade once with the installer or ZIP](updating.md#update-on-windows) |
| `Could not replace` on Windows | Close other copies of Alter Zero, check that you can write to the install folder, and try again |
| `unexpected executable name` on Windows | Restore the ZIP's original filename, `alter-zero.exe`, before updating |
| A `.alter-zero-*.bak` file remains after a Windows update | Cleanup can be interrupted when a shell exits. After closing old sessions and verifying the new version with `--version`, you can delete the leftover backup |
| `… installed … — update it with npm instead` (or pnpm, Yarn, Bun) | Run the command it prints |
| `… is a cargo build directory, not an install` | Update the clone with `git pull` and build again |
| `/usr/bin is not writable` | This is the AUR package: update it with your AUR helper |
| `… is not writable` | The binary is in a directory only root can write: run `sudo alter-zero update` |
| `could not check for a release: …` | Check the connection, or set `HTTPS_PROXY` if you're behind a proxy |

## Signing in and models

### It keeps running the offline demo

The footer shows `dummy_model_name` until a model is chosen. Saving a key or
signing in isn't enough on its own: after `/login`, pick a model with
`/model`. In a script or CI, set `ALTER_ZERO_PROVIDER`, `ALTER_ZERO_MODEL` and
the provider's key ([Connect a model](connecting-models.md#connect-with-environment-variables)).

### A provider is missing or unavailable in `/model`

- `/model` lists only providers you've connected. A red `unavailable` note
  gives the reason, usually a key that is wrong or has run out.
- A variable exported in your shell wins over the key saved by `/login`. If
  `/login` doesn't seem to change anything, look for an old
  `export OPENROUTER_API_KEY=…` (or similar) in your shell's startup files.
- After changing a key, press **Ctrl+R** in `/model` to fetch the lists again.
- `Can't switch to <model>: run /login to set <VARIABLE>` means that
  provider's key is missing.

### Meta Muse fails before showing a device code

If you see `expected value at line 1 column 1`, update Alter Zero and
retry `/login`. If the message says `check access to auth.meta.com`,
make sure the machine running Alter Zero can reach `auth.meta.com`
over HTTPS without a proxy redirecting it to a web page. The key exchange
also needs access to `api.meta.ai`.

### A browser sign-in never finishes on a remote machine

The browser has to reach a port on the machine running Alter Zero. Use the
device-code option where there is one: GitHub Copilot, ClinePass, Meta Muse, xAI Grok,
and **Device code login (headless)** for ChatGPT Codex. Otherwise forward the
port in your SSH session: `ssh -L 1455:127.0.0.1:1455` for ChatGPT Codex,
`ssh -L 51121:127.0.0.1:51121` for Google Antigravity. For Anthropic, an API
key avoids the browser altogether.

### Messages from a provider

| Message | What to do |
| --- | --- |
| `This account has no Copilot access yet — enable Copilot Free at github.com/settings/copilot, then run /login again.` | Do that; a Business or Enterprise seat may need your admin to allow third-party editors |
| `Your ChatGPT sign-in has expired. Run /login and sign in again.` | Sign in again with `/login` |
| `OpenAI refused this request. A ChatGPT plan that includes Codex is needed.` | The account's plan doesn't include Codex |
| `Meta refused this API key — check it at https://dev.meta.ai/api-keys or paste another with /login` | Copy the key again from dev.meta.ai, or make a new one, and paste it with `/login` |
| `Meta rejected the temporary key — send your message again to get a new one` | Send the message again; Meta Muse makes a new key for it |
| `this Meta account has no billing set up — …` | Add a payment method at dev.meta.ai, or switch providers with `/model` |
| `Meta signed you in but refused to issue an API key for this account …` | The Meta account has no Muse subscription: check it at dev.meta.ai, or make an API key there and connect the **Meta** row instead |
| `this account has reached its Anthropic spend limit — …` | Raise the limit in the Anthropic Console, or switch providers with `/model` |
| `… is rate-limiting this account — …` | Wait for the limit to reset, or switch models |
| `the model declined this request` | The model won't do this. What it said of it follows, if anything. Reword the message, or switch models with `/model` |
| `the provider's content filter stopped the reply` | Your provider's filter objects to the message or to the reply. Reword the message, or switch providers with `/model` |

### A local model doesn't answer

| Message | What to do |
| --- | --- |
| `Nothing is answering at 127.0.0.1:1234 — is LM Studio's server running?` | Start the server in LM Studio's Developer tab, or with `lms server start` |
| `Nothing is answering at 127.0.0.1:9931 — is Llama.cpp's server running?` | Start `llama-server`. If it is running, check its port: a build from before October 2026 uses 8080, so enter `127.0.0.1:8080` in `/login` |
| `Llama.cpp at … is still loading its model — …` | Wait until `llama-server` has loaded the model, then try again |
| ``Could not reach Ollama at … — is `ollama serve` running?`` | Start Ollama, or point `OLLAMA_HOST` at the machine running it |
| `Ollama has no model named …` | `ollama pull <model>`, or pick one it has in `/model` |
| `… does not support tool calling on Ollama — …` | Pick a model that supports tools, or turn **Tools** off in `/settings` |
| `… is loaded with a context window too small for this conversation — …` | Raise the model's context length in LM Studio, or load it with `lms load <model> --context-length 32768` |
| `… is running with a context window of 4096 tokens, too small for this conversation — …` | Restart `llama-server` with the `--ctx-size` the message names, or shorten the conversation with `/compact` |
| `Saved — unset OLLAMA_HOST in your environment, which overrides it` | Your shell sets the address too; unset it there so the saved one is used |
| `… certificate is not trusted — it may be self-signed. …` | Point `ALTER_ZERO_CA_FILE` at the server's CA certificate |

### Behind a proxy or a company certificate

Set `HTTPS_PROXY` (and `NO_PROXY` for hosts to reach directly) before starting
Alter Zero. If your network re-signs HTTPS traffic, point `ALTER_ZERO_CA_FILE`
at your company's CA certificate, a PEM file. Both are read at startup.

### `Waiting for internet…`

The connection dropped, and the turn waits for it to come back instead of
failing. It carries on by itself once the network returns; **Esc** stops
waiting. Set **Error retry** to `0` in `/settings` to fail at once instead.

### Replies stop short

`The model's reply kept getting cut off at its output token limit, even after
2 continuations.` means the answer was too long for the model's output limit.
Ask for the work in smaller steps, or lower the thinking level with **Ctrl+T**
so more of the limit goes to the answer.

## The terminal

### Shift+Enter sends instead of starting a new line

Your terminal reports Shift+Enter as a plain Enter. Use **Ctrl+J** or
**Alt+Enter**, which work everywhere.

If other keys behave oddly after Alter Zero starts, set
`ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT=1`: it stops asking the terminal to
report keys like Shift+Enter, which then sends, while **Ctrl+J** and
**Alt+Enter** still start a new line.

### Alt shortcuts don't work on macOS

**Alt+↑** (edit the queue) and **Alt+B**/**Alt+F** need the terminal to send
Option as Meta. Turn that on in Terminal's or iTerm2's keyboard settings.

### Lines are missing when you scroll up

As lines arrive, Alter Zero has the terminal move the conversation up without
touching the input box. Nearly every terminal keeps the lines that leave the
top that way; if yours doesn't, start with `ALTER_ZERO_SCROLL_MARGINS=0`, which
scrolls the whole screen instead. Nothing is lost either way: **Ctrl+O** always
shows the whole conversation.

Right after a rewind, a resize or a `/resume`, a long conversation is still being
written back into the scrollback behind the screen. Over ssh that takes a few
seconds, the oldest lines first. Scroll up again once it is done. Some terminals
show the top two rows of the screen flicker meanwhile.

### Pictures show as coloured blocks

Real images need a terminal with an image protocol, such as kitty, Ghostty,
iTerm2 or WezTerm. Inside tmux, Alter Zero draws blocks unless tmux passes
images through. With tmux 3.3 or newer, turn passthrough on for the pane, then
tell Alter Zero which protocol your terminal speaks:

```bash
tmux set-option -p allow-passthrough on
ALTER_ZERO_IMAGE_PROTOCOL=kitty az      # iterm2 for iTerm2 and WezTerm
```

To keep it, add `set -g allow-passthrough on` and
`set -g default-terminal "tmux-256color"` to `~/.tmux.conf`, then open a new
pane.

If pictures come out blank instead, your terminal claimed an image protocol it
can't fully draw: start with `ALTER_ZERO_IMAGE_PROTOCOL=halfblocks` to use
blocks.

In a container, pass your terminal's identity into `docker exec` with
`-e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX`. The
[container guide](../../docker/README.md#pictures-in-your-terminal) covers
both cases in detail. To turn pictures off, set **Show images** to `off` in
`/settings`.

### Ctrl+V doesn't paste an image

| Message | What to do |
| --- | --- |
| `no desktop clipboard in this session (neither DISPLAY nor WAYLAND_DISPLAY is set). …` | You're over SSH or in a container: save the image where the agent can reach it and ask it to read the path. The Kali container can reach your desktop's clipboard if you create it with `docker/run.sh --clipboard` |
| `no image on the clipboard — …` | Copy the picture itself, not a link or a page selection |
| `<model> does not support image input` | Switch to a model that reads images with `/model` |

On macOS, use **Ctrl+V**; **Cmd+V** belongs to the terminal's Paste menu. Where
the terminal keeps Ctrl+V for itself, try **Alt+V** or **Ctrl+Alt+V**.

### `/copy` says it copied, but the clipboard is empty

Over SSH, copying goes through your terminal with an escape sequence (OSC 52)
that some terminals ignore or ask about first; check your terminal's
clipboard settings. Inside tmux, `/copy` puts the text in tmux's buffer and
tmux passes it on. If it doesn't reach your system clipboard, add your
terminal type to tmux's clipboard list in `~/.tmux.conf`:

```text
set -as terminal-features ',xterm-256color:clipboard'
```

### Links show their address, or aren't clickable

Alter Zero hides a link's address only in terminals known to open links. Under
tmux, and in editor terminals, addresses stay visible on purpose. Set
`ALTER_ZERO_LINK_TARGETS=hide` or `show` to choose yourself.

### tmux keeps flagging the window as active

The banner mascot animates while a conversation is empty. Turn **Animate
mascot** off in `/settings`.

## Sessions, permissions and extensions

### `No conversation found to continue in <dir>`

`-c` looks only in the exact directory you're in, so `~/app/src` doesn't find a
conversation from `~/app`. Use `az -r` and switch the filter to
**All** to see every directory's.

### `This conversation is open in another app`

Another Alter Zero is running this conversation: in another terminal tab, a
tmux or screen window, or an SSH session. Quit it there, or move it to another
conversation with `/clear` or `/resume`, then press **r**. Only a running
Alter Zero holds a conversation, so if you can't find it,
`pgrep -lx 'alter-zero|az'` lists the running ones
(`Get-Process alter-zero, az -ErrorAction Ignore` in PowerShell). To carry on without it, press **f** to fork the
conversation, or **n** to start a new one
([more](saving-and-resuming.md#a-conversation-open-in-another-terminal)).

A headless run (`-p`) stops with `This conversation is open in another app
(session {id}). Close it there and try again.` for the same reason; the id is
the one `--resume` takes, and the one the other terminal prints when it quits.

### A rewind or resume undid my own edits

With checkpoints on, rewinding and resuming reset the whole working directory
to the snapshot, including your own changes since then. The state from just
before the restore is kept in the checkpoint store under
`~/.alter-zero/checkpoints/`, as a Git history you can recover files from
([how checkpoints work](../sessions/checkpoint.md)).

### `Checkpoints off — …`

Checkpoints are refused for some directories, and the message says why: your
home directory, a system directory, a shared folder such as `/tmp` itself, or
a directory too big to snapshot each turn
(`… files / … is too big to snapshot per turn`). Start Alter Zero in the
project folder, or raise the limits with `ALTER_ZERO_CHECKPOINT_MAX_FILES` and
`ALTER_ZERO_CHECKPOINT_MAX_BYTES`.

### `Denied by auto mode classifier`

In `auto` mode, the reviewer refused a command that is risky and that you
hadn't asked for; the cell shows its reason. If you want it, tell the agent to
go ahead: the reviewer reads your messages, so naming the command or answering
"yes" is enough. Some things it refuses whoever asks, such as wiping your home
directory; run those yourself with `!`, or switch to `manual` with
**Shift+Tab** and approve them on the prompt. **Ctrl+D** then **Tab** shows what
the reviewer was told
([how it decides](permissions-and-safety.md#how-the-reviewer-in-auto-mode-works)).

`Auto mode's safety check has blocked 3 actions in a row` is the ordinary
prompt, shown because the reviewer keeps saying no: you decide.
`Auto mode's safety check failed: …` means the review itself couldn't run,
usually because the model was unavailable.

### My "don't ask again" rules disappeared

`~/.alter-zero/permissions.json` stopped being valid JSON, so it was read as
empty. Alter Zero warns about it when it starts, and the next time you allow
something for good it writes over the file. Keep the file valid when editing it
by hand, and quit Alter Zero first.

### A hook doesn't run

Check, in order:

1. It was trusted: `/hooks` marks untrusted hooks `⚠ not trusted`.
2. **Hooks** is on in `/settings` for this directory.
3. You restarted after editing `hooks.json`.
4. `/warnings` doesn't list `hooks.json`.
5. A model is connected; the offline demo runs no hooks.
6. The matcher has no spaces around `|`, and a script that checks `tool_name`
   accepts the lowercase names (`bash`, `write`).

### An MCP server shows `✘ failed` or `△ needs authentication`

It's in `/warnings` too, and **Enter** there opens it. Or open it in `/mcp`:
the `Error:` line says what went wrong, and **Authenticate** signs in. [MCP
servers](using-mcp-servers.md#when-a-server-doesnt-work) covers the common
causes.

### `/resume is disabled while a task is in progress`

`/resume`, `/compact`, `/recap` and `/init` work between turns. Wait for the
turn to finish, or press **Esc** to stop it.

### No recap is waiting when I come back

One is written only when all of these hold:

1. You were away for five minutes after the agent had finished, background
   agents included, or for as long as **Auto recap** in `/settings` says. The
   wait runs from when the terminal lost the focus, or from your last key if
   it doesn't report that. On Linux and macOS the time the computer sleeps
   does not count.
2. The conversation has at least three finished turns, and two of them since
   its last recap. A turn you stopped is not a finished one.
3. **Auto recap** is not set to `never`.

A terminal that still has the focus is taken to have you at it, however long
you type nothing. `/recap` writes one at any time.

One that fails while you are away says nothing. Run `/recap` to see why.

### `Recap failed: …`

| The line ends with | What to do |
| --- | --- |
| `HTTP 401: …`, `HTTP 402: …`, `HTTP 403: …` | Your provider turned the request down, in the words that follow, and would turn down a message too. Sign in again with `/login`, add credit, or switch providers with `/model` |
| `the answer ran too long` | The model never got to the end. Run `/recap` again, turn thinking off with **Ctrl+T**, or pick another model with `/model` |
| `the answer filled the model's context window` | Pick a model with a larger context window. For one on your own machine, load it with more context |
| `the provider's content filter stopped the reply` | Something in the conversation trips your provider's filter. Switch providers with `/model` |
| `the model declined this request` | The model won't take up something in the conversation. Pick another with `/model` |
| `the model gave no recap` | It answered with something else, as very small models do. Run `/recap` again, or pick a larger model |

## Still stuck?

- **Ctrl+D** shows exactly what the model was sent, and `alter-zero -p
  --verbose` logs each step of a run.
- Ask in the [Discord](https://discord.gg/EDBSpmq2fV).
- Open a [GitHub issue](https://github.com/linuztx/alter-zero/issues) with
  your terminal, your OS, `az --version` and the steps that reproduce the
  problem. A screenshot helps with anything visual. Ask the agent to report
  the bug and the built-in `alter-zero` skill gathers those details, drafts
  the issue and gives you a link that opens it on GitHub, filled in, for you
  to check and submit.
