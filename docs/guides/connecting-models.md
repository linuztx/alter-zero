# Connect a model

Alter Zero doesn't come with a model of its own: you connect one you already
have access to. Run `/login` once to connect, then `/model` to choose which
model to work with. This page covers every way to connect, choosing a model and
how hard it thinks, and connecting from environment variables for scripts.

Until something is connected, Alter Zero runs its offline demo, and the footer
shows `dummy_model_name`.

## Pick a way to connect

`/login` sorts every provider into one of three lists.

| Provider | `/login` list | What you need |
| --- | --- | --- |
| Anthropic Console | Sign in with an account | An Anthropic Console account; usage is billed to your API organisation |
| ChatGPT Codex | Sign in with an account | A ChatGPT plan that includes Codex, such as Plus or Pro |
| ClinePass | Sign in with an account | A ClinePass subscription on a personal Cline account |
| GitHub Copilot | Sign in with an account | A Copilot plan, including Copilot Free once it is enabled on your account |
| Google Antigravity | Sign in with an account | A Google account with Antigravity quota (unofficial, see below) |
| Meta Muse | Sign in with an account | A Meta account with a Muse subscription (unofficial, see below) |
| xAI Grok | Sign in with an account | A SuperGrok subscription (unofficial, see below) |
| Agent Zero API | Sign in with an API key | A key from the [Agent Zero dashboard](https://agent-zero.ai/p/community/api-dashboard/) |
| Anthropic | Sign in with an API key | A key from the [Claude Console](https://platform.claude.com/settings/keys) |
| Cline | Sign in with an API key | A key from your [Cline account](https://app.cline.bot/dashboard/account), paid from its credits |
| Meta | Sign in with an API key | A [Meta Model API key](https://dev.meta.ai/api-keys) for Muse models |
| Ollama Cloud | Sign in with an API key | A key from [ollama.com](https://ollama.com/settings/keys) |
| OpenRouter | Sign in with an API key | A key from [OpenRouter](https://openrouter.ai/workspaces/default/keys) |
| Venice | Sign in with an API key | A key from [Venice](https://venice.ai/settings/api) |
| Llama.cpp | Sign in with a local model | [llama.cpp](https://llama.app)'s `llama-server` running on this or another machine |
| LM Studio | Sign in with a local model | [LM Studio](https://lmstudio.ai/download) running its server |
| Ollama | Sign in with a local model | [Ollama](https://ollama.com/download) running on this or another machine |

Anything else that speaks the OpenAI API, such as Groq, DeepSeek or vLLM, can
be added in a file of your own: see
[Add your own provider](#add-your-own-provider).

The first page counts what you have already connected in each list and names
what the highlighted one signs in to. Press **1**, **2** or **3** to open a
list, or move to it with **↑/↓** and press **Enter**.

Each list shows `✔ configured` beside the providers you have connected and
describes the highlighted one. Type to search by name or description,
**Enter** picks a provider, and **Esc** clears the search, then steps back to
the row you came from.

## Sign in with an account

1. Run `/login`, choose **Sign in with an account**, and pick the service.
2. The page shows a link. Alter Zero never opens a browser itself, so the
   sign-in works over SSH and in containers too: click the link (most
   terminals make it clickable) or press **c** to copy it.
3. Approve the sign-in in your browser. Device-code sign-ins also show a
   one-time code in a box to enter or confirm on that page; **c** copies the
   code instead.
4. The page closes by itself once you've approved, with a message such as
   `Signed in to GitHub Copilot (Copilot Free — 42 chat requests left this
   month) — run /model to use it`.

The page counts down while it waits, and **Esc** cancels. If the sign-in fails,
the reason replaces the waiting line in red.

| Service | How the sign-in works | Good to know |
| --- | --- | --- |
| GitHub Copilot | Device code | Copilot Free must be enabled at [github.com/settings/copilot](https://github.com/settings/copilot). A Business or Enterprise seat may need your admin to allow third-party editors. Model details, such as the context window and vision, come from Copilot. |
| ChatGPT Codex | Browser login, or Device code login on a machine without a browser | You choose between the two first. It also brings speed tiers (`/fast`), persistent mode (`/persistent`) and image generation. |
| Anthropic Console | Browser | Billed to your API organisation exactly like an API key, with the same [`/fast`](#use-a-faster-speed-tier). It is not a sign-in for a Claude Pro or Max subscription. |
| ClinePass | Device code | $9.99 a month for 2–5× usage on Cline's curated open coding models (`cline-pass/…` in `/model`). Personal accounts only. |
| Google Antigravity | Browser | Gemini, Claude and GPT-OSS on your Antigravity quota. Unofficial: Google may restrict accounts used outside Antigravity ([details](../providers/antigravity.md)). |
| Meta Muse | Device code | Approve in your browser. The [unofficial Muse sign-in](../providers/meta.md#muse-subscription) checks Model API access and renews temporary keys automatically. If Meta rejects the account token, sign in again. |
| xAI Grok | Device code; the link already carries the code, which you confirm | Grok models with their context windows and reasoning levels. Unofficial: xAI doesn't document this sign-in for other apps ([details](../providers/xai.md)). |

### Signing in on a remote machine

Device-code sign-ins work anywhere, because you approve them from any device:
GitHub Copilot, ChatGPT Codex's **Device code login (headless)**, ClinePass, Meta Muse and
xAI Grok.

A browser sign-in finishes by sending your browser back to a port on the
machine running Alter Zero. On a remote machine, forward that port in the SSH
session you start Alter Zero from, and open the link in your local browser:

```bash
ssh -L 1455:127.0.0.1:1455 you@server     # ChatGPT Codex (browser login)
ssh -L 51121:127.0.0.1:51121 you@server   # Google Antigravity
```

For Anthropic on a remote machine, an API key avoids the browser round trip
altogether.

## Add an API key

1. Run `/login`, choose **Sign in with an API key**, and pick the provider.
2. The page says where to create a key and where yours will be saved. Paste it
   (it shows as dots) and press **Enter**.
3. A message confirms where it went, such as
   `Saved OPENROUTER_API_KEY — run /model to use openrouter`.

The key isn't tested when you save it. A wrong key shows up when `/model`
lists that provider as unavailable, or when the first request is refused.
Saving a key doesn't switch models either: pick one with `/model` next.

## Connect a local model

Start the server first, and keep it running:

| Server | How to start it | Its address |
| --- | --- | --- |
| Llama.cpp | `llama-server -m model.gguf --ctx-size 32768` | `http://127.0.0.1:9931` |
| LM Studio | The Developer tab, or `lms server start` | `http://127.0.0.1:1234` |
| Ollama | The Ollama app, or `ollama serve` | `http://127.0.0.1:11434` |

Then connect to it:

1. Run `/login`, choose **Sign in with a local model**, and pick your server.
2. The field shows the address above. Press **Enter** to use it, or type
   another, such as `gpu-box:1234` for a server on another machine. For one
   behind a reverse proxy, type the whole API address with its path, such as
   `https://proxy.example/llama/v1`.
3. Alter Zero tests the connection before saving anything, then confirms with
   something like `Connected to LM Studio — 3 models · run /model to pick one`.

If the test fails, it says why, for example
`Nothing is answering at 127.0.0.1:1234 — is LM Studio's server running?`.
Fix the cause and press **Enter** to test again. If the server asks for a
token, a second step asks for it.

Some things to know about local models:

- **Tools.** The agent works by calling tools. If an Ollama model doesn't
  support tool calling, the error says so; pick another model or turn **Tools**
  off in `/settings`. A llama.cpp model whose chat template has no tools may
  print its calls as text instead, and the answer is the same.
- **Context length.** Ollama sends each model a context window of up to 32,768
  tokens unless the model's own `num_ctx` or `OLLAMA_CONTEXT_LENGTH` says
  otherwise. In LM Studio, raise the model's context length if Alter Zero
  reports it too small, or load it with
  `lms load <model> --context-length 32768`. For llama.cpp, restart
  `llama-server` with a larger `--ctx-size`. The footer picks the new size up
  after your next message.
- **Thinking.** **Ctrl+T** offers what the model supports on Ollama and
  llama.cpp. LM Studio models think as LM Studio is configured, so it does
  nothing for them.
- **An older llama.cpp.** A build from before October 2026 listens on port
  8080, so type `127.0.0.1:8080` in `/login`. An old enough one also needs
  `--jinja` before its models can call tools.
- **Several llama.cpp models.** Start `llama-server` with `--models-dir` and a
  folder of GGUF files instead of `-m`, and `/model` lists them all. The one
  you pick is loaded by your first message, so that reply takes longer. Add
  `--ctx-size` to see its context window before then.
- **A llama.cpp key.** If you started the server with `--api-key`, enter that
  key when `/login` asks for a token.
- **Self-signed certificates.** For a server behind HTTPS with its own
  certificate authority, point `ALTER_ZERO_CA_FILE` at the CA certificate (a
  PEM file) before you start Alter Zero.

To reach the models Ollama hosts instead, use **Ollama Cloud** with an API key,
or sign your local Ollama in with `ollama signin` so its `-cloud` models are
listed under Ollama.

## Choose a model

Run `/model` to see models from all your connected providers. The provider
tags line up beside the visible models. You can search for either the
displayed `chatgpt-codex` or its configured id, `chatgpt_codex`.

The **✓** marks the model in use. Move the **→** to preview a different
model before switching. Below the list you can see its name and any
reported context window, reasoning, image input, fast mode and persistent
mode that fit on the line.

If a provider says `not refreshed`, you can still pick from its saved list.
An `unavailable` provider has no saved list. Check the reason below the list
and follow any sign-in instructions.

- Type to search by model, provider or name; **↑/↓** move and **Enter** picks.
- **Ctrl+R** fetches every list again. Lists are otherwise kept for up to an
  hour, so a model a provider has just added may need a refresh.
- **Esc** clears the search, then closes the picker.

The choice applies to this session and to new sessions started in this
directory, and a directory you open for the first time starts on your most
recent choice. "This directory" means the exact folder you started in, so
`~/app` and `~/app/src` can each have their own model. Each saved conversation
also remembers its model and resumes on it.

The footer names the model in use, then its thinking level, then its provider,
for example `◆ gpt-6.1-terra high (chatgpt-codex)`. In a narrow terminal the
provider is left out.

You can switch while the agent is working; the new model takes over from the
next turn.

## Set how hard it thinks

Models that reason before they answer offer levels such as `low`, `medium` and
`high`. The footer shows the current level beside the model name.

- **Ctrl+T** steps to the next level, wrapping around, and says what it chose,
  such as `Thinking: high`.
- `/effort` lays the levels out on a slider: **←/→** move, **d** goes back to
  the model's default, **Enter** confirms and **Esc** cancels.

Both work mid-turn and apply from your next message. ChatGPT, OpenRouter,
Copilot, Anthropic, xAI, Venice, Cline, Antigravity and Ollama offer levels
where the model supports thinking. [Meta Muse](../providers/meta.md) models
always think. Muse Spark defaults to `high`; Muse Ember and Muse Wonder
default to `max`. The available levels run from `minimal` to `xhigh` or
`max`, depending on the model. A model that doesn't think says so when you
press **Ctrl+T**.

Some ChatGPT Codex models also have `ultra`, above `max`. It doesn't think
deeper than `max` does. Instead, the agent hands parts of a big job to
[subagents](using-subagents.md) without being asked, which uses the most of your
plan. You choose it with `/effort`, since **Ctrl+T** skips it, and it lasts for
the conversation: a new one goes back to the level you had before.

## Use a faster speed tier

Some models answer faster for more. When the active model offers that, a
command for it appears in the `/` palette right after `/model`, such as
`/fast`, with what it costs beside it. Run it to switch and run it again to
return to standard speed; the footer shows `fast` while it's on. It stays off
until you turn it on.

| Service | Models | What it costs |
| --- | --- | --- |
| ChatGPT Codex | Those whose listing names a speed tier | More of your plan, such as `1.5x speed, increased usage` |
| Anthropic, by API key or Console sign-in | Claude Opus 5.5, Claude Fable 5.2 and Claude Mythos 5.2 | `Up to 2.5x speed, 2x the token price` |
| | Claude Opus 5 | The same, as a research preview for accounts Anthropic has let in |

On Anthropic, `/fast` speeds up the writing of an answer, not the wait for its
first word. Turn it on at the start of a conversation rather than deep into
one: the two speeds don't share a prompt cache, so the first message after a
switch is billed for the whole conversation again. Turned off while the agent
works, it stops at the agent's next request.

A fast request can be refused while the model itself is fine. Your message is
still answered, at standard speed, and the app says what happened:

- `Fast mode paused for 1m: rate limit reached` — you're past the fast limit,
  or Anthropic is short of fast capacity. The footer shows `fast paused`, and
  fast mode comes back by itself.
- `Fast mode off: no access to it for claude-opus-5 on this account` — your
  account doesn't have it on this model. `/fast` tries again.

## Keep it on a long-running task

Some work is mostly waiting: a deployment, a long build, a test run on another
machine. In persistent mode the model stays with it. It checks, waits and
checks again within one turn, and hands back when the work is done or it needs
you. Some ChatGPT Codex models have the mode. When the active one does,
`/persistent` appears in the `/` palette.

```text
/persistent
Watch the deployment and tell me when it's live
```

The footer reads `persistent` in place of the thinking level, and a wait shows
as `● Sleeping…` with how long it is for. You don't have to sit it out:

- **Send a message.** The wait ends, and the model answers you and goes on with
  the task. It ends early in the same way when a command or a subagent in the
  [background](everyday-use.md#run-things-in-the-background) finishes. A message
  with a pasted image can't join a running turn: it goes out when the turn
  ends, or at once if you press **Esc**.
- **Ctrl+B** ends the wait, so the model checks now.
- **Esc** ends the turn.

The model can write to you in the middle of its work too, to answer you, ask
you something or report a result. Its message looks like any reply, and the work
goes on. Answer whenever you like: it reads your message at its next step. To
be alerted when you're away from the terminal, add
[a hook](using-hooks.md#events) for it.

Run `/persistent` again to turn the mode off and go back to the thinking level
you had. Picking a level with **Ctrl+T** or `/effort` turns it off too. While
the agent is working, either change applies from the next turn. The mode needs
**Tools** on in `/settings`; while they're off, your conversation runs at its
thinking level.

A turn like this can run for hours, and each check uses some of your plan
(`/usage` shows what's left). So the mode is never on by itself: it belongs to
the conversation you turned it on in, including when you resume it. A new
conversation starts without it, after `/clear` as in a new session.

OpenAI's instructions for the mode give `gpt-6.3-astra` 24 hours for each turn
and ask it to use them fully. So it checks and improves its work more than it
otherwise would, and spends more of your plan, even on a small task. Say how
long something may take if it matters: a limit you set comes first.

## See how much of your plan is left

`/usage` shows the limits of each subscription you've signed in to: how much of
each window you've used and when it resets. The one in use is listed first.
**r** refreshes, **c** copies the link to the provider's own usage page, and
**Esc** closes it. Meta Muse reports token counts on each turn but has no
plan figures here. API keys don't appear here, since they're billed per token.

## Add your own provider

Any service with an OpenAI-compatible API can be added in
`~/.alter-zero/providers.toml`. The file adds to the built-in providers rather
than replacing them, and `/login`, `/logout` and `/model` re-read it each time they open,
so there's no need to restart.

```toml
[providers.groq]
name = "Groq"
api_key_url = "https://console.groq.com/keys"

[providers.groq.kwargs]
api_base = "https://api.groq.com/openai/v1"
```

Groq now appears under **Sign in with an API key**. Its key is saved as
`GROQ_API_KEY`: the id in capitals plus `_API_KEY`. Keys never go in this
file.

A server on your own machine that needs no key, such as vLLM, takes
`auth = "optional_key"`. It is then listed under local models and in `/model`
without a sign-in:

```toml
[providers.vllm]
name = "vLLM"
auth = "optional_key"

[providers.vllm.kwargs]
api_base = "http://localhost:8000/v1"
```

A block that uses a built-in provider's id changes only the keys it sets, for
example to send an extra header to OpenRouter. If the file has a mistake, a
message names the line and what was wrong whenever `/login`, `/logout` or `/model` opens.
[docs/providers/user-providers.md](../providers/user-providers.md) lists every
key and every message.

## Connect with environment variables

To start on a provider without `/login`, such as in a script or a CI job, set
its key and pick the provider and model before launch:

```bash
export OPENROUTER_API_KEY="your-api-key"
export ALTER_ZERO_PROVIDER=openrouter
export ALTER_ZERO_MODEL="your-model-id"   # as /model lists it
alter-zero
```

| Provider | `ALTER_ZERO_PROVIDER` | Credential variable |
| --- | --- | --- |
| Agent Zero API | `a0_venice` | `A0_VENICE_API_KEY` |
| Anthropic | `anthropic` | `ANTHROPIC_API_KEY` |
| Anthropic Console | `anthropic_console` | `ANTHROPIC_CONSOLE_REFRESH_TOKEN` |
| ChatGPT Codex | `chatgpt_codex` | `CHATGPT_CODEX_REFRESH_TOKEN` |
| Cline | `cline` | `CLINE_API_KEY` |
| ClinePass | `cline_pass` | `CLINE_ACCOUNT_REFRESH_TOKEN` |
| GitHub Copilot | `github_copilot` | `GITHUB_COPILOT_TOKEN` |
| Google Antigravity | `antigravity` | `ANTIGRAVITY_REFRESH_TOKEN` |
| Llama.cpp | `llamacpp` | `LLAMACPP_HOST` for the address; `LLAMACPP_API_KEY` if it needs one |
| LM Studio | `lmstudio` | `LMSTUDIO_HOST` for the address; `LM_API_TOKEN` if it needs one |
| Meta | `meta` | `META_API_KEY` |
| Meta Muse | `meta_muse` | `META_MUSE_IDENTITY_TOKEN` |
| Ollama | `ollama` | `OLLAMA_HOST` for the address; `OLLAMA_HOST_API_KEY` if it needs one |
| Ollama Cloud | `ollama_cloud` | `OLLAMA_API_KEY` |
| OpenRouter | `openrouter` | `OPENROUTER_API_KEY` |
| Venice | `venice` | `VENICE_API_KEY` |
| xAI Grok | `xai_grok` | `XAI_GROK_REFRESH_TOKEN` |

A local server needs no key, so its provider and model are enough:

```bash
ALTER_ZERO_PROVIDER=llamacpp ALTER_ZERO_MODEL="your-model" alter-zero
```

How these combine with what `/login` saved:

- A variable set in your environment wins over the same name in
  `~/.alter-zero/.env`. An empty value counts as unset.
- `ALTER_ZERO_PROVIDER` and `ALTER_ZERO_MODEL` win over the model saved for the
  directory, and over the model a resumed conversation was using. They apply
  to that run only and are never saved.
- Meta Muse keeps the identity token until Meta expires it. Run `/login`
  again when prompted. The temporary Model API key stays in memory.
- Account sign-ins with rotating refresh tokens write the new token back to
  `.env`. Copy them from there for a machine that can't sign in, but expect an
  exported copy to stop working once the token has renewed; signing in on that
  machine avoids it.

Network settings are read from the environment too. `HTTPS_PROXY`,
`HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY` route requests through a proxy, and
`ALTER_ZERO_CA_FILE` (or `SSL_CERT_FILE`) adds a PEM bundle of certificate
authorities to the ones built in.

## Change or remove a sign-in

- **Replace a key or switch accounts:** run `/login` again for the same
  provider. The new value replaces the old one.
- **Remove a saved key or OAuth sign-in** with `/logout` between turns.
  Type part of the provider name, press **Enter** and review the file and
  variable. **Cancel** is selected first. Choose **Sign out** to remove the
  credential for every directory that uses that file. Providers sharing the
  same key appear together. A local server keeps its address. If you use
  `ALTER_ZERO_API_KEY`, it appears once as **Shared API key** and remains
  available to providers without their own key until you remove it too.
- The key your session is using is marked **in use**, and its
  confirmation warns before you remove it. If the active model loses its
  key, the conversation stays open in the offline demo. Use `/model` to
  choose another provider or `/login` to reconnect. If a shell variable
  still supplies the key, unset it and restart Alter Zero. To revoke
  access on other machines, use the provider’s account settings.
- After changing a key outside the app, press **Ctrl+R** in `/model` so the
  lists are fetched again with it.

## When something goes wrong mid-turn

- **No connection.** Instead of failing, the turn waits: the status line reads
  `Waiting for internet…` and the request is retried until the network is back.
  **Esc** stops waiting.
- **A brief error from the provider** (a timeout, a rate limit, a server
  error) is retried up to three times. Change the count with **Error retry** in
  `/settings`; `0` turns retries, and the wait for a connection, off.
- **A reply cut off** at the model's output limit, or one that came back empty,
  is continued automatically, up to twice in a row.
- **Images and a model that can't see them.** Pasting an image while such a
  model is active warns `<model> does not support image input`, and the model
  receives a note in place of the picture. Switch to a vision model with
  `/model` to send it.

For sign-in and connection errors, see [Troubleshooting](troubleshooting.md).

## Related

- [Quickstart](quickstart.md): connecting a model as part of a first session.
- [Configure Alter Zero](configuration.md): every file under `~/.alter-zero/`
  and every environment variable.
- [Scripting and CI](scripting-and-ci.md): running with no screen, configured
  entirely from the environment.
