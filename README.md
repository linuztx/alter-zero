<div align="center">

<img src="assets/banner.svg" alt="Alter Zero" width="100%">

# Alter Zero

### Give your terminal a lightweight coding agent.

Read, build, debug, and review code with an agent that works alongside you.<br>
Use the same tools for cybersecurity research, technical investigation, and everyday automation.

<p>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Built_with-Rust-F5A97F?style=for-the-badge&amp;logo=rust&amp;logoColor=white&amp;labelColor=181825" alt="Built with Rust" height="32"></a>
  <a href="#quick-start"><img src="https://img.shields.io/badge/Platforms-Linux_%7C_macOS_%7C_Windows-89B4FA?style=for-the-badge&amp;labelColor=181825" alt="Platforms: Linux, macOS, and Windows" height="32"></a>
  <a href="https://github.com/linuztx/alter-zero/releases"><img src="https://img.shields.io/badge/Version-0.26.0-89DCEB?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;labelColor=181825" alt="Version: 0.26.0" height="32"></a>
  <br>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-A6E3A1?style=for-the-badge&amp;logo=apache&amp;logoColor=white&amp;labelColor=181825" alt="License: Apache 2.0" height="32"></a>
  <a href="#support-the-project"><img src="https://img.shields.io/badge/Support-Donate-CBA6F7?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white&amp;labelColor=181825" alt="Support Alter Zero" height="32"></a>
  <a href="https://ko-fi.com/linuztx"><img src="https://img.shields.io/badge/Ko--fi-Support-F38BA8?style=for-the-badge&amp;logo=kofi&amp;logoColor=white&amp;labelColor=181825" alt="Support Alter Zero on Ko-fi" height="32"></a>
  <a href="https://discord.gg/EDBSpmq2fV"><img src="https://img.shields.io/badge/Discord-Join-5865F2?style=for-the-badge&amp;logo=discord&amp;logoColor=white&amp;labelColor=181825" alt="Join the Alter Zero Discord" height="32"></a>
  <a href="https://deepwiki.com/linuztx/alter-zero"><img src="https://deepwiki.com/badge.svg" alt="Ask DeepWiki"></a>
  <a href="https://rustyard.store/apps/alter-zero/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard"></a>
</p>

[Quick start](#quick-start) ·
[Guides](#guides) ·
[Features](#features) ·
[Model providers](#model-providers) ·
[Commands & shortcuts](#commands--shortcuts) ·
[Support](#support-the-project) ·
[Acknowledgements](#acknowledgements)

</div>

<!--
<div align="center">
<img alt="Alter Zero terminal coding agent demo" src="assets/alter-zero-demo.gif" width="100%" />
</div>
-->

<div align="center">
  <a href="https://youtu.be/eAinQDsIgcU?si=LTMiDcpW6ybPhWIE">
    <img src="https://img.youtube.com/vi/eAinQDsIgcU/maxresdefault.jpg" alt="Watch the Alter Zero video demo on YouTube" width="100%">
  </a>
  <br>
  <strong><a href="https://youtu.be/eAinQDsIgcU?si=LTMiDcpW6ybPhWIE">Watch the video demo on YouTube</a></strong>
</div>

---

## Why Alter Zero

Alter Zero is an open-source AI coding agent written in Rust, inspired by Claude Code and Codex CLI. It works directly in your project: reading files, making edits, running commands, and checking results while you follow along in your terminal. Coding is its focus, with the flexibility to investigate security issues, explore unfamiliar systems, and automate tasks using your existing tools.

| What you get | Why it matters |
| --- | --- |
| **Work you can follow** | Live command output, readable diffs, and a task checklist make progress easy to inspect. |
| **Control over execution** | Choose a permission mode, review proposed changes, and steer the agent while it works. |
| **Your choice of model** | Connect with a supported subscription or API key, run local models with Ollama, LM Studio or llama.cpp, or add an OpenAI-compatible provider. |
| **Room to extend** | Add specialist subagents, reusable skills, lifecycle hooks, and MCP servers to fit your workflow. |
| **A native terminal experience** | A single Rust binary designed with a small memory footprint, persistent sessions, inline images, and keyboard-driven controls. |

**Startup, CPU and RAM.** We ran each agent three times per benchmark in this repository on the same Linux machine. Idle CPU is the lowest 30-second average. The other measurements are medians. Startup ends when the first typed text appears. Editing covers typing, pasting and deleting a draft without sending it.

| Coding agent | Version | Startup | Lowest idle CPU | Editing CPU | Idle RAM (RSS) |
| --- | --- | ---: | ---: | ---: | ---: |
| **Alter Zero** | **0.24.0** | **19 ms** | **0.000%** | **0.417%** | **12.30 MiB** |
| Codex CLI | 0.177.1 | 338 ms | 0.147% | 1.927% | 296.24 MiB |
| Claude Code | 2.1.345 | 381 ms | 0.806% | 4.768% | 195.90 MiB |
| OpenCode | 2.5.1 | 505 ms | 2.968% | 16.824% | 445.78 MiB |

One fully occupied logical CPU is 100%. See the measurements and reproduction steps for [startup](docs/performance/startup.md#startup-across-configured-coding-harnesses), [30 seconds at idle](docs/performance/idle-cpu.md#idle-cpu-across-configured-coding-harnesses), [prompt editing](docs/performance/input-latency.md#active-cpu-across-configured-coding-harnesses) and [memory](docs/performance/memory.md#idle-ram-across-configured-coding-harnesses).

![Alter Zero v0.25.0 in Windows Terminal, with Task Manager showing az.exe at 0% CPU and 3.2 MB of memory](assets/alter-zero-windows-task-manager.png)

Windows Task Manager showed `az.exe` at 0% CPU and 3.2 MB of memory after a reply. This is a single reading, separate from the Linux benchmarks above.

## Quick start

Alter Zero runs on **Linux** (x86_64, arm64), **macOS** (Intel, Apple silicon), and **Windows** (x64, ARM64) in a modern terminal. The native Windows build uses PowerShell; inside WSL, use the Linux build.

### Install

One line on Linux or macOS:

```bash
curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh
```

It picks the build for your machine, verifies its SHA-256 against the checksum published with the release, installs `alter-zero` into `~/.local/bin` with `az` beside it as a shorter name, and tells you if that directory is not on your `PATH`. If another program already answers to `az`, such as the Azure CLI, the script leaves it alone.

![Installing Alter Zero on Linux and launching it with `az`](assets/alter-zero-install.gif)

On Windows, run this in PowerShell:

```powershell
irm 'https://raw.githubusercontent.com/linuztx/alter-zero/main/install.ps1' -UseBasicParsing -TimeoutSec 30 -ErrorAction Stop | iex
```

It picks and verifies the native ZIP for your machine, installs `alter-zero.exe` to `%LOCALAPPDATA%\AlterZero\bin` with `az.exe` beside it, unless another `az` is on your `Path`, and adds that folder to your user `Path` and the current shell. No administrator access or separate ZIP tool is needed.

On Linux or macOS, you can also install with npm:

```bash
npm install -g @linuztx/alter-zero
```

The [installation guide](docs/guides/installation.md) covers every method, including the AUR package, a manual download and uninstalling, and [Update Alter Zero](docs/guides/updating.md) covers `az update` and pinning a version. Only the install scripts add `az`: with npm, from the AUR, from source or a ZIP you unpack yourself, or where `az` is another program, type `alter-zero` wherever this page says `az`.

<details>
<summary><strong>Install options</strong></summary>

On Linux and macOS, set `ALTER_ZERO_INSTALL_DIR` to install somewhere else, `ALTER_ZERO_VERSION=vX.Y.Z` to pin a release, or `ALTER_ZERO_INSTALL_AZ=0` to leave out `az` (on Windows too). See [Install on Windows](docs/guides/installation.md#install-on-windows) for pinning in PowerShell. [`CHANGELOG.md`](CHANGELOG.md) records what changed between versions.

```bash
ALTER_ZERO_INSTALL_DIR="$HOME/bin" ALTER_ZERO_VERSION=v0.1.0 \
  sh -c "$(curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh)"
```

For a manual install, each release publishes a `SHA256SUMS` file beside its archives, so you can [download, verify, and extract one by hand](docs/guides/installation.md#download-a-release-by-hand).

</details>

<details>
<summary><strong>Run it in a Kali Linux container</strong></summary>

From your project folder, run the Kali Rolling image from [Docker Hub](https://hub.docker.com/r/linuztx/alter-zero-kali)
with Docker or Podman. It supports Linux AMD64 and ARM64.
Host networking lets you open the agent's development servers on
`localhost` and lets the container reach your local services. On Docker
Desktop 4.34+, enable host networking or
[use bridge mode](docker/README.md#publish-selected-ports-in-bridge-mode).

```bash
docker run --rm -it --network host \
  --cap-drop NET_RAW --security-opt no-new-privileges \
  -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID -e TMUX \
  -v alter-zero-home:/root --mount type=bind,src="$PWD",dst=/workspace \
  docker.io/linuztx/alter-zero-kali:latest alter-zero
```

Edits in `/workspace` change files in the current folder. The named volume
keeps sign-ins and sessions when you quit. With rootful Docker on Linux,
new files can belong to root. See the [container guide](docker/README.md)
for version tags, the clipboard and [pictures inside tmux](docker/README.md#pictures-in-your-terminal).

</details>

### Build from source

You need [rustup](https://rustup.rs) and a C compiler. The repository pins the Rust toolchain, which rustup installs automatically.

```bash
git clone https://github.com/linuztx/alter-zero.git
cd alter-zero
cargo install --path .
alter-zero
```

Without a configured provider, Alter Zero opens an offline demo with scripted turns so you can explore the interface. To work on your own tasks:

1. Run **`/login`** and choose a supported subscription, API provider, or local model server. Follow the prompts to connect.
2. Run **`/model`** to choose a model. Alter Zero remembers your selection for this directory.
3. Describe a task, review any approval prompts, and follow the work as it happens.

Sign-ins added through `/login` are saved to `~/.alter-zero/.env`, outside your repository. Use `/` to browse commands or `?` in an empty composer to see shortcuts.

The [quickstart guide](docs/guides/quickstart.md) walks through a first session step by step, and [Connect a model](docs/guides/connecting-models.md) covers each provider's sign-in.

<details>
<summary><strong>Connect with environment variables</strong></summary>

You can also select your provider before launch. Set its API key variable and provider ID, then start the app. For example, with OpenRouter:

```bash
export OPENROUTER_API_KEY="your-api-key"
export ALTER_ZERO_PROVIDER=openrouter
az
```

Choose a model with `/model`, or set `ALTER_ZERO_MODEL` to its model ID before launching.

</details>

## Put it to work

Start with a concrete task and let the agent work through it with you.

| Use case | Try asking |
| --- | --- |
| **Coding and debugging** | "Find why this test fails, fix the cause, and run the relevant tests." |
| **Cybersecurity research** | "Review this repository for security vulnerabilities. Trace each finding to the code and suggest a fix." |
| **Technical investigation** | "Trace how authentication works in this project and explain where access checks happen." |
| **Automation** | "Write a script that summarises these logs and flags recurring errors." |

## Guides

Step-by-step guides for using Alter Zero, from the first install to extending the agent, live in [`docs/guides/`](docs/guides/README.md).

| Get started | Work with the agent | Extend it |
| --- | --- | --- |
| [Install](docs/guides/installation.md) | [Everyday use](docs/guides/everyday-use.md) | [Skills](docs/guides/using-skills.md) |
| [Quickstart](docs/guides/quickstart.md) | [Permissions and safety](docs/guides/permissions-and-safety.md) | [Subagents](docs/guides/using-subagents.md) |
| [Connect a model](docs/guides/connecting-models.md) | [Sessions: save, resume, rewind](docs/guides/saving-and-resuming.md) | [Hooks](docs/guides/using-hooks.md) |
| [Configure](docs/guides/configuration.md) | [Scripting and CI](docs/guides/scripting-and-ci.md) | [MCP servers](docs/guides/using-mcp-servers.md) |
| [Update](docs/guides/updating.md) | [Commands and keys](docs/guides/commands-and-keys.md) | [Plugins](docs/guides/using-plugins.md) |

Something not working? Start with [Troubleshooting](docs/guides/troubleshooting.md).

## Model providers

Connect to a supported subscription service, API provider, or local model server. Use `/login` to connect and `/model` to choose your model. [Connect a model](docs/guides/connecting-models.md) walks through each one.

| Provider | How you connect | Good to know |
| --- | --- | --- |
| **ChatGPT Codex** | Subscription, with a ChatGPT Plus or Pro account: a browser sign-in, or a one-time device code on a headless machine. | Uses the account sign-in flow; no API key to paste. |
| **GitHub Copilot** | Subscription, using a one-time device code. | Model capabilities, including context window, vision, and reasoning levels, come from Copilot. |
| **Anthropic** | API key or account sign-in through the Anthropic Console. | Usage is billed to your API organisation with either method. |
| **OpenRouter** | API key. | Access models from multiple providers through one account. |
| **Ollama** | Local model: enter your server's address, which is tested before it's saved; no key required. | Run inference on your own machine with locally hosted models. |
| **LM Studio** | Local model: enter your server's address, tested the same way; a token only if the server requires one. | Run the models you downloaded in [LM Studio](https://lmstudio.ai/download); start its server first. |
| **Llama.cpp** | Local model: enter your `llama-server`'s address, tested the same way; a key only if you started it with one. | Run any GGUF model with [llama.cpp](https://llama.app), or a whole folder of them. Its [context window and thinking levels](docs/providers/llama-cpp.md) are read from the server. |
| **Ollama Cloud** | API key. | Use open models hosted by Ollama. |
| **Google Antigravity** | Google account sign-in in the browser. | Gemini, Claude and GPT-OSS on your Antigravity quota. Unofficial: Google may restrict accounts used outside Antigravity ([details](docs/providers/antigravity.md)). |
| **xAI Grok** | Subscription (SuperGrok), with an xAI account sign-in using a one-time device code. | Grok models with their context windows and reasoning levels from xAI's own API. Unofficial: xAI doesn't document this sign-in for other apps ([details](docs/providers/xai.md)). |
| **Meta** | A [Meta Model API key](https://dev.meta.ai/api-keys). | [Muse](docs/providers/meta.md) chat models with image input, adjustable thinking and prompt caching. |
| **Meta Muse** | Muse subscription, with a one-time device code. | The [unofficial account sign-in](docs/providers/meta.md#muse-subscription) renews the temporary Model API key automatically. |
| **Cline** | API key. | The models behind the Cline extension and CLI, through [Cline's OpenAI-compatible API](https://app.cline.bot) — Anthropic, OpenAI, Google and more, billed to your account's credits. |
| **ClinePass** | Subscription ($9.99/month), with a Cline account sign-in. | 2-5x usage on Cline's curated open coding models — the plan's `cline-pass/…` models appear in `/model`. |
| **Venice** | API key. | Venice.ai's private, uncensored models straight from [Venice's own API](https://venice.ai/settings/api) — the same catalog the Agent Zero API proxies, reached with your own account. |
| **Agent Zero API** | API key. | Accesses Venice.ai models through the Agent Zero proxy, with a free daily quota for [A0T](https://www.agent-zero.ai/p/token/) token holders. |

The footer shows your active model, thinking mode, speed tier, provider and context usage. **Ctrl+T** cycles the model's supported reasoning levels and **`/effort`** lays them out on a slider (←/→ to adjust), a ChatGPT or Claude model with a speed tier gets a command for it (**`/fast`**, `/ultrafast`) that [answers faster for more](docs/guides/connecting-models.md#use-a-faster-speed-tier), a ChatGPT model that has a persistent mode gets **`/persistent`**, which keeps it on a long-running task until the work is done, vision support is checked before sending images, and requests support prompt caching where the provider allows it.

<details>
<summary><strong>Add a provider of your own</strong></summary>

Any service with an OpenAI-compatible API, or a local server such as vLLM, can be added in `~/.alter-zero/providers.toml`. The file adds to the providers above rather than replacing them:

```toml
[providers.groq]
name = "Groq"
api_key_url = "https://console.groq.com/keys"

[providers.groq.kwargs]
api_base = "https://api.groq.com/openai/v1"
```

Save its key with `/login` (this one is read from `GROQ_API_KEY`), then choose a model with `/model`. Both re-read the file, so there's no need to restart. A block that names a built-in provider changes only the keys it sets. [`docs/providers/user-providers.md`](docs/providers/user-providers.md) covers every key, local servers that need no key, and what each error message means.

</details>

## Features

### Follow the work as it happens

- **Readable file changes.** Numbered, syntax-highlighted file views and diffs highlight the characters that changed. Open [`/diff`](docs/slash-commands/diff.md) to review staged, unstaged, and untracked Git changes in a full-screen viewer.

  <img alt="Alter Zero's full-screen Git changes viewer, with changed files on the left and highlighted additions to README.md on the right" src="assets/alter-zero-diff.png" width="100%" />

- **Live commands and task progress.** Command output streams into the conversation, long results collapse into expandable previews, and a checklist tracks multi-step work.
- **Parallel and background work.** Tool batches are announced before execution. Move a running command to the background with **Ctrl+B**, then use **Down** from an empty composer to inspect or stop it.
- **Decisions in context.** Inline questions support multiple-choice and free-text answers. Send a message with **Enter** to steer the running turn, or use **Tab** to queue a follow-up.

### Choose how much control to keep

- **Review at the approval prompt.** Inspect proposed file content, diffs, and commands before approving them. Approve once, allow a rule for the project, or reject with instructions using **Tab**. **Ctrl+E** asks for a command explanation.
- **Four permission modes.** `manual` asks before file changes and commands; `edit` allows file changes; `auto`, the default, adds a reviewer for routine commands; `master` runs unattended. Cycle modes with **Shift+Tab** and keep rules per project.
- **Run it without a screen.** `alter-zero -p "…"` answers one prompt for a script, a cron job or a CI step: the answer on stdout, or JSON with `--output-format`, and an exit status to branch on. Nothing waits for a reply; `--permission-mode` decides what runs unasked. See [Scripting and CI](docs/guides/scripting-and-ci.md).
- **Checkpoints and rewind.** Enable checkpoints per directory to snapshot your working files in a separate store. **Esc Esc** returns to an earlier message and, when a checkpoint is available, restores the files with it.
- **Nothing runs on its own unseen.** When the app starts, it lists any new or changed hook, yours or a project's, and any new project MCP server, showing exactly what each runs. A hook runs only once you trust it, a server only once you enable it, and `/hooks` and `/mcp` change either later.
- **Credentials by placeholder.** Store a credential with `/secrets` and the agent can use its placeholder without seeing the value. See [how secrets are stored and used](docs/slash-commands/secrets.md).

### Give the agent the right tools

- **Subagents.** Delegate focused work to agents with their own context, model, and tool access. Built-in `general-purpose`, `explore` and `fork` agents are editable (a `fork` starts from a copy of the conversation, so a one-line prompt is enough), and you can open a running agent's session to chat, send follow-up work, or stop it — while the main agent does the same by each agent's id: checks its progress, sends a finished agent a follow-up with its context intact, or stops it.
- **Skills.** Add reusable `SKILL.md` folders, run one by opening a message with its `/name`, mention one with `$`, or browse them with `/skills`. Built-in `web-search` searches the web and reads pages and PDFs through Keenable with no key, with Exa, Parallel, Tavily and Jina Reader as fallbacks; `yt-dlp` downloads media from YouTube, TikTok, SoundCloud and over a thousand other sites with the separately installed CLI; `alter-zero` answers questions about Alter Zero itself from its docs, helps you write your own skills, and drafts bug reports for you to check and submit.
- **Public tunnels.** The built-in `flaredantic` skill guides you through exposing a local service via Cloudflare, Microsoft Dev Tunnels, Tailscale Funnel, Pinggy, localhost.run, Serveo or bore using the separately installed `flare` CLI. A tunnel makes the service publicly reachable; review what you expose.
- **Image generation.** Signed in with ChatGPT, any model can make and edit images through the built-in `imagegen` tool and skill, ported from Codex, on your ChatGPT plan. See [image generation](docs/tools/imagegen.md).

  <img alt="Alter Zero showing three generated illustrations for an anime-inspired travel site inline in the terminal: a train at dusk, a forest shrine, and a lantern-lit waterfront" src="assets/alter-zero-imagegen.png" width="100%" />

- **MCP servers.** Connect tools over stdio, HTTP, or SSE, including remote servers with OAuth. A server's prompts and skills become slash commands, the agent reads its resources, its long jobs run in the background, and what it needs to ask you comes up as a form. Manage connections with `/mcp` or `az mcp`.
- **Plugins.** Install Agent Plugins, Claude Code plugins and Codex plugins from any marketplace — a GitHub repository, a git URL or a directory — with `/plugins` or `az plugin`. A plugin's skills, agents, hooks and MCP servers join yours, and nothing of it runs until you have trusted it. See [plugins](docs/guides/using-plugins.md).
- **Hooks and project instructions.** Use `hooks.json` to approve, reject, or adjust tool calls and supply context. `AGENTS.md` files carry your project's conventions; `/init` helps create one.

The guides cover each in turn: [skills](docs/guides/using-skills.md), [subagents](docs/guides/using-subagents.md), [hooks](docs/guides/using-hooks.md), [MCP servers](docs/guides/using-mcp-servers.md) and [plugins](docs/guides/using-plugins.md).

### Pick up where you left off

- **Saved conversations.** `/resume` opens a searchable session picker. Use `--continue` for the latest session in this directory or `--resume <id>` for a specific one.
- **Settings that stay with the project.** Model choices, permissions, skills, the mascot and the spinner are remembered per directory, and every saved conversation resumes on the model it was using. Input history carries across sessions and is searchable with **Ctrl+R**.
- **Managed context.** `/context` shows what fills the context window and how much of it the prompt cache served, and `/usage` how much of each subscription's plan you've used. `/compact` summarises long conversations, with automatic compaction as the window fills. A session scratchpad holds temporary scripts and notes outside your project.

### Make the terminal yours

- **Rich output.** Stream Markdown, tables, highlighted code, and collapsible reasoning blocks, with clickable URLs and file paths in supported terminals.
- **Inline images.** Paste screenshots with **Ctrl+V**. Images render natively in kitty, Ghostty, iTerm2 and WezTerm, with a character-based fallback elsewhere.
- **Inspect the session.** **Ctrl+O** opens the expanded transcript; **Ctrl+D** shows the context sent to the model. Start a line with `!` for a shell command or use `@` to pick a file.
- **Live customisation.** Preview eleven themes with `/theme`, six animated mascots with `/mascot`, and nine spinners with `/spinner`, from a slow tide to bars on a fast beat. In `/settings`, choose whether your terminal tab shows the thread and project, just the thread, or its own title.
- **Works with herdr.** In a [herdr](https://herdr.dev) pane, the sidebar shows when the agent is working, waiting on your approval, or done, and a restarted herdr resumes the conversation. In a [herdr-core](https://herdr.dev/core) terminal, `hc` shows the same states under the agent's name. Herdr Desktop shows the same thread and project title as your terminal. A [local session](docs/guides/configuration.md#working-inside-herdr) automatically adds the Crest icon and an Alter Zero launcher to Herdr Desktop.

  <img alt="Alter Zero in Herdr Desktop, with its Crest icon and the thread title in the agents list, the tab and the pane header" src="assets/herdr-desktop.png" width="100%" />

## Commands & shortcuts

The essentials are always one keystroke away: `/` opens commands, and `?` in an empty composer shows shortcuts. [Commands and keys](docs/guides/commands-and-keys.md) lists every command, key and option by context.

<details>
<summary><strong>Slash commands</strong></summary>

| Command | What it does |
| --- | --- |
| `/clear` | Clear the conversation |
| `/copy` | Copy the last response to the clipboard |
| `/export` | Copy or save the conversation as plain text |
| `/diff` | Review staged, unstaged, and untracked Git changes in a full-screen viewer |
| `/goal` | [Set or inspect a goal](docs/guides/everyday-use.md#set-a-goal). Type a space to choose clear, edit, pause or resume |
| `/init` | Create an `AGENTS.md` contributor guide |
| `/compact` | Summarise the conversation to free up context |
| `/context` | See what fills the context window: tokens per category, the free space and the cache hit rate |
| `/usage` | See your subscriptions' usage limits: each window's share used and when it resets |
| `/archive` | Archive the current chat and start a new one; `/resume` lists it under **Archived** |
| `/resume` | Resume a saved chat |
| `/recap` | [See where the work stands](docs/guides/everyday-use.md#catch-up-after-a-break) and what comes next, in a few sentences |
| `/model` | Switch the active model |
| `/fast`, `/ultrafast`, … | [Switch the model's speed tier](docs/guides/connecting-models.md#use-a-faster-speed-tier) — one command per tier, shown only on a model that offers it |
| `/effort` | Choose how much the model thinks: its levels on a slider, each one described, the model's default marked |
| `/persistent` | Keep the model on a long-running task until it is done, waiting between checks — shown only on a model that lists the mode |
| `/fork` | Continue in a copy of the current chat, the original kept to resume |
| `/worktree` | Work in a separate git worktree: continue this chat or start a new one in a new checkout, or switch to or remove one |
| `/cd` | [Move to another directory](docs/guides/saving-and-resuming.md#move-to-another-directory) and bring the chat along: `/cd ~/dev/api`, or `/cd -` to go back |
| `/login` | Sign in, add an API key, or connect a local model |
| `/logout` | Remove a saved API key or OAuth sign-in |
| `/settings` | Open the settings menu |
| `/theme` | Choose the colour theme |
| `/mascot` | Choose the banner mascot |
| `/spinner` | Choose the status spinner style |
| `/hooks` | Browse hooks and trust or stop trusting each one |
| `/skills` | Browse skills and enable or disable each one |
| `/mcp` | Manage MCP servers |
| `/plugins` | Browse, install and manage plugins and their marketplaces |
| `/donate` | Support the project with a crypto donation |
| `/sponsor` | Sponsor the developer or get in touch |
| `/discord` | Join the community on Discord |
| `/secrets` | Store credentials the agent uses by placeholder, `<secret:NAME>`, without ever seeing the value |
| `/quit` | Exit the app |
| `/` and a skill's name | Run that skill: `/web-search what changed in the newest Postgres release?` |
| `/server:prompt` | Run a prompt one of your MCP servers offers |
| `/server:skill` | Run a skill one of your MCP servers offers |

</details>

<details>
<summary><strong>Keyboard shortcuts</strong></summary>

| Key | Action |
| --- | --- |
| `Enter` | Send, or hand a message to the running turn |
| `Tab` | Queue a follow-up turn |
| `Alt+↑` | Pull a queued message back to edit |
| `Shift+Enter` / `Ctrl+J` | Insert a newline |
| `↑` / `↓` | Recall input history |
| `Ctrl+R` | Search input history |
| `Esc` | Interrupt the running turn |
| `Esc Esc` | Step back to a previous message and rewind |
| `Ctrl+O` | Open the full transcript |
| `Ctrl+D` | Show the context sent to the model |
| `Ctrl+T` | Cycle the thinking mode |
| `Shift+Tab` | Cycle the permission mode |
| `Ctrl+B` | Move a running command or agent to the background |
| `↓` (empty composer) | Manage background shells and agents |
| `Ctrl+V` | Paste an image |
| `!` | Run a shell command |
| `@` | Pick a file path |
| `$` | Mention a skill |
| `/` | Open the command palette, your skills listed under the commands |
| `Ctrl+W` / `Ctrl+U` / `Ctrl+K` | Delete the previous word, to the start of the line, to the end of the line |
| `Ctrl+C` | Clear the draft, then quit |

</details>

<details>
<summary><strong>Command-line options</strong></summary>

```text
Usage: az [OPTIONS] [PROMPT]
       az -p [OPTIONS] [PROMPT]
       az mcp <COMMAND>
       az plugin <COMMAND>
       az update

Arguments:
  [PROMPT]                      Send this message as the first turn

Options:
  -c, --continue                Continue the most recent conversation in this directory
  -r, --resume [ID]             Resume a conversation by id, or pick one from a list
  -C, --cwd <DIR>               Run in DIR instead of the current directory
      --permission-mode <MODE>  manual, edit, auto or master, for this run only
      --system-prompt <TEXT>    Replace the built-in system prompt for this run
      --system-prompt-file <PATH>
                                The same, read from a file
      --append-system-prompt <TEXT>
                                Add to the system prompt for this run
      --append-system-prompt-file <PATH>
                                The same, read from a file
  -h, --help                    Print help
  -V, --version                 Print version

Print mode:
  -p, --print                   Answer once with no screen: the answer on stdout, problems on stderr
      --output-format <FORMAT>  text, json or stream-json
      --max-turns <N>           Stop after N model replies
      --verbose                 Log each step of the run to stderr
```

Start a task directly, or continue the work from your last session:

```bash
az "fix the failing test"
az -c "now review the changes"
```

Or run it from a script, a cron job or CI, with no terminal at all. Scripts use the full name, which every install has:

```bash
alter-zero -p "Run the test suite and summarize the failures" > report.md
git diff origin/main | alter-zero -p --output-format json "Review this diff"
```

[Scripting and CI](docs/guides/scripting-and-ci.md) covers the output formats, exit codes and permission modes.

Run `az mcp --help` for MCP server management commands, and `az update` to install the newest release over the binary you are running (an npm install updates with `npm install -g @linuztx/alter-zero@latest`).

</details>

## Where things live

Your sign-ins, saved sessions, input history, and per-directory settings live under `~/.alter-zero/`. Keep shared extensions there, or add project-specific ones alongside your code. [Configure Alter Zero](docs/guides/configuration.md) covers settings, files and environment variables.

<details>
<summary><strong>Configuration and extension paths</strong></summary>

| Location | Contents |
| --- | --- |
| `~/.alter-zero/.env` | Keys and tokens saved through `/login` |
| `~/.alter-zero/agents/` and `~/.alter-zero/skills/` | Your shared agent definitions and skills |
| `~/.alter-zero/hooks.json` and `~/.alter-zero/mcp.json` | Your shared hooks and MCP servers |
| `.alter-zero/` in a project | Project-specific `agents/`, `skills/`, `hooks.json`, and `mcp.json` |
| `.agents/skills/` in a project and `~/.agents/skills/` | Skills shared with Codex and other agents |
| `.agents/plugins/marketplace.json` in a project or your home folder | A plugin marketplace that `/plugins` lists without being added |
| `AGENTS.md` | Project instructions read by the agent |

Claude Code-style `.claude/skills/` and `.mcp.json` files are also supported. Hooks, yours and a project's, and a project's MCP servers run only after you approve them when the app starts.

</details>

## Support the project

Alter Zero is free and open source. If it earns a place in your terminal, a donation keeps the work going. `/donate` shows these addresses inside the app, each in a copyable box.

| Coin | Supported network(s) | Address |
| --- | --- | --- |
| BTC (Bitcoin) | Bitcoin Native SegWit | `bc1qhwamfrwuhz64pk00l75ykfff2ang22ns64chf7` |
| ETH (Ethereum) | Ethereum, Linea, Base, Arbitrum, BNB Chain, OP, Polygon | `0xEAf6fbabB9DBE7a23BfE22A7A6c4aCe02063524b` |
| SOL (Solana) | Solana | `Gwhv5c6uAa6aAz1MjwzV9QJpbm7CJWy2kuCeZ75mFc94` |

Prefer GitHub? Sponsor the developer at [github.com/sponsors/linuztx](https://github.com/sponsors/linuztx), or write to <linuztx@gmail.com>. `/sponsor` shows both inside the app.

> **Important:** Send only on a network listed for that address. Confirm that the asset and selected network match before sending. An address may look valid on another network, but funds sent on an unlisted or mismatched network may be unrecoverable.

Thank you.

Alter Zero receives code reviews from [CodeRabbit](https://www.coderabbit.ai) through its open-source program.

<p>
  <a href="https://www.coderabbit.ai">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://www.coderabbit.ai/content/assets/logo-for-dark-backgrounds-media.png">
      <img src="https://www.coderabbit.ai/content/assets/logo-for-light-backgrounds-media.png" alt="CodeRabbit" height="28">
    </picture>
  </a>
</p>

## License

Alter Zero is released under the [Apache License 2.0](LICENSE). Copyright 2026 [linuztx](https://github.com/linuztx).

## Acknowledgements

Alter Zero is made possible by the people, projects, and communities behind it:

- [Agent Zero](https://agent-zero.ai) and its team for supporting the development of Alter Zero, including the free [A0T](https://www.agent-zero.ai/p/token/) inference credits used during testing.
- [Claude Code](https://claude.com/claude-code) and [Codex CLI](https://github.com/openai/codex) for the interaction patterns that helped shape Alter Zero.
- [ratatui](https://ratatui.rs) and [crossterm](https://github.com/crossterm-rs/crossterm) for the foundation of the terminal UI.

See the additional [technical credits](docs/credits.md).
