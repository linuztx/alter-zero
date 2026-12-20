# The real LLM backend and the `/model` picker

The app ships with a canned [`DummyAi`](../../src/stream/dummy/mod.rs) so it runs offline and
`smoke.sh` stays deterministic. This document covers the **real** backend that
streams from any OpenAI-compatible endpoint, the flag that toggles the dummy back
on, and the inline **`/model`** picker that lists and switches models.

## The seam

Nothing about the event loop changes: the backend is still a
[`stream::ReplySource`](../../src/stream/source.rs) whose
`spawn(prompt, images, context, tx, cancel)` runs on a plain OS thread that
*only sends* `StreamEvent`s and polls the `CancelToken`. `main.rs` holds the
backend as a **`Box<dyn ReplySource>`** instead of a concrete `DummyAi`, so
`/model` can swap it at runtime (`start_turn`/`flush_next_queued` take
`&dyn ReplySource`). `context` is the whole conversation derived from history
— the multi-turn memory a real model needs, with image attachments sent as
embedded `data:` URLs — see `docs/context/context.md`.

## The `llm` module (the I/O boundary for a real model)

`src/llm/` is the only place that talks HTTP. Its pure cores are unit-tested; the
network calls are boundary code (like `main.rs`/`term.rs`), verified by hand.

| file | role | pure? |
| --- | --- | --- |
| `llm/mod.rs` | `ChatMessage`, module glue, `LlmError`/`Result` | mostly |
| `llm/cache.rs` | prompt-cache request shaping — which models need explicit `cache_control` breakpoints, and the wire-JSON rewrite that places them (`docs/llm/prompt-caching.md`) | **pure** |
| `llm/config.rs` | `providers.toml` → `Provider`/`ProvidersConfig`, the user's own file laid over the built-ins with every problem in it worded for a toast (`docs/providers/user-providers.md`), `ModelConfig`, key/model resolution, the `AuthScheme` that splits a pasted key from a subscription sign-in (`docs/providers/copilot.md`) | **pure** |
| `llm/copilot.rs` | GitHub Copilot: the device flow's wire shapes and poll verdict, the OAuth→bearer exchange every request resolves through, and the request identity its API insists on (`docs/providers/copilot.md`) | split |
| `llm/cline.rs` | Cline's account sign-in: the WorkOS device flow's shapes and verdicts, the register/refresh envelope, the `workos:` bearer spelling, the freshness rule (pure); the flow's HTTP calls, the access-token cache and the rotation write-back (`docs/providers/cline.md`) | split |
| `llm/keystore.rs` | `EnvFile` — the `.env` reader/writer the `/login` flow persists keys through | **pure** |
| `llm/settings.rs` | `Settings` — the `config.json` reader/writer persisting the `/model` selection across runs, **per working directory** (`docs/config/per-directory-state.md`) | **pure** |
| `llm/thinking.rs` | `ThinkingSplitter` — peels `<think>`/`<reasoning>` tags (and native `reasoning` deltas) out of the stream | **pure** |
| `llm/reasoning.rs` | `ThinkingMode`/`ReasoningSupport` — the Ctrl+T thinking-mode cycle + its request body (`docs/llm/reasoning.md`) | **pure** |
| `llm/service_tier.rs` | `ServiceTier`/`SpeedState` — codex's fast mode: the speed tiers a ChatGPT model lists, each one a palette command of its own (`/fast`, `/ultrafast`) that toggles it, riding the request as `service_tier` (`docs/llm/fast-mode.md`) | **pure** |
| `llm/openai.rs` | `OpenAiClient` — endpoint/payload build (pure) + the blocking SSE stream (boundary). The request is a typed `ChatRequest` written from the messages by reference; `build_payload` is the JSON-tree view the tests read | split |
| `llm/openai/completion.rs` | Completion evidence and stop signals for verified replies | pure |
| `llm/body.rs` | how a request leaves the process (`docs/performance/memory.md`): `BodySource`, the trait each wire's owned request implements by writing its typed, borrowed form; `streamed_request`, which serializes it on its own thread into a bounded pipe of 64 KB chunks the transport pumps, with `Content-Length` from a counting pass — so a body carrying a picture is never held whole | **pure** |
| `llm/models.rs` | `/v1/models` response → `Vec<ModelEntry>` (parse pure; fetch boundary; each entry carries its model's reasoning capability — `docs/llm/reasoning.md`; records decode one at a time off borrowed `RawValue` slices, never a whole-list tree — `docs/performance/memory.md`; the Ollama wire's `/api/tags` + `/api/show` walk lives here too, as does a Cline sign-in's: the ClinePass plan's published list, each model's facts borrowed from Cline's catalog — `docs/providers/cline.md`) | split |
| `llm/model_cache.rs` | the `/model` picker's list cache — the kept listing's file format (`CachedListing`), what a kept list is worth when the picker opens (`freshness`: fresh, stale and shown while fetched again, or another server's), the fingerprint of what a listing is fetched through, the file a provider's listing lives in, and the fetches still out (`FetchLedger`: one live ticket per provider, superseded by a newer fetch, waited on by a reopen, retired by a `/login` save or by an open that will not wait on it) with what an open does about each provider (`plan`) (`docs/llm/model-cache.md`) | **pure** |
| `llm/ollama.rs` | Ollama's **native** wire format (`wire_api = "ollama"`): the `OLLAMA_HOST` grammar, the `/api/chat` body (`options.num_ctx` — the reason it exists beside Ollama's `/v1`), the NDJSON fold, the catalog parse with the context-window rule, and the explained refusals (`docs/providers/ollama.md`) | **pure** |
| `llm/cloud_code.rs` | Google's **Cloud Code Assist** wire format (`wire_api = "cloud_code"`): the `{project, model, request}` envelope around Gemini's `generateContent` body, the per-family tool schemas (`parametersJsonSchema` for Gemini, the bridge's six keywords for Claude/GPT-OSS), thinking per family, the SSE fold, and the process-wide memo of the thought signatures (and Claude thinking) a later request must hand back (`docs/providers/antigravity.md`) | mostly |
| `llm/antigravity.rs` | the Google Antigravity sign-in: the PKCE URLs and grants, the agy CLI `User-Agent`, `loadCodeAssist`/`onboardUser`'s shapes, the catalog's curation and level grouping, the explained refusals (pure); the flow, the token cache, the project lookup and the catalog fetch (`docs/providers/antigravity.md`) | split |
| `llm/meta.rs` | the Muse catalog and per-model output limit, device sign-in, Model API key exchange and in-memory cache (`docs/providers/meta.md`) | split |
| `llm/device.rs` | shared RFC 8628 form, device code and token responses, link checks, polling and cancellation (`docs/providers/xai.md`, `docs/providers/meta.md`) | split |
| `llm/xai.rs` | the xAI Grok sign-in, its grant and refresh bodies, the cache-lifetime rule, the account's name, the advice, and what a request to xAI's API does differently — the schema keywords it refuses, Off as the effort `none` (pure); the flow, the token cache with its single-use rotations, and the issuer override (`docs/providers/xai.md`) | split |
| `llm/backend.rs` | `LlmBackend: ReplySource` — bridges the SSE deltas to `StreamEvent`s | boundary |
| `llm/recap/request.rs` | Derive the tool-free model configuration, select a schema and handle a rejected format | pure |
| `llm/recap.rs` | Tool-free conversation recaps, response limits and retry policy (`docs/slash-commands/recap.md`) | split |

### Why blocking `reqwest`, a transport thread, and a hand-rolled SSE reader

`ReplySource::spawn` hands the loop a `std::thread::JoinHandle`, exactly like
`DummyAi` — no nested tokio runtime. Every **blocking network operation** — the
`send()` that uploads the request body and waits for the response headers, and
each body `read()` — runs on a further **detached transport thread**
(`openai::run_transport`) that forwards body chunks (or the failure that ended
the stream) over a `std::sync::mpsc` channel; a clean EOF just drops the
sender. The streaming thread drains that channel (`openai::drain_stream`, pure
w.r.t. the network and unit-tested by feeding the channel): it reassembles SSE
`data:` frames across arbitrary chunk boundaries and polls the `CancelToken`
every ~50 ms while the channel is quiet — the same cooperative-cancellation
shape as the dummy's `nap`, but with Esc/quit acknowledged promptly **even
while the network blocks**. On a cancel the drain returns immediately and
drops its receiver; the transport thread exits at its next channel send (or
when its current operation times out), detached and bounded — never joined.

The client's per-operation timeout (`openai::NET_OP_TIMEOUT`, 120 s — blocking
`reqwest` applies it to the whole send/header exchange and to each body read)
is purely a **stall detector**: generous enough for a vision request's
multi-megabyte base64 upload and a busy provider's slow first header, while
still bounding a genuinely dead connection, whose timeout becomes an ordinary
retryable failure. Its 3 s predecessor (`STREAM_OP_TIMEOUT`) doubled as the
cancel wake, and that coupling failed exactly the slow-but-alive requests: a
pasted image whose upload couldn't fit 3 s spent its whole retry budget
re-hitting the same wall (`retrying 1/3 … 3/3`, then the surfaced timeout),
and a slow header exchange flashed spurious retry counters a few seconds into
a normal text turn.

A [recap](../slash-commands/recap.md) overrides the HTTP timeout on
its own request so a slow model can take three minutes to respond.
It reuses the same client and connection pool. The recap worker enforces
one three-minute deadline across all attempts.

Chat Completions decodes each frame's choices once for text, reasoning,
tool calls and finish signals. A malformed usage report cannot swallow
a valid choice. Ordinary turns keep partial text. A caller that needs a
complete answer can request verification and supply a timeout. Only
these calls track conflicting choices and refusals or inspect a malformed
choice for a stop signal. Cloud Code keeps tool signatures from ordinary
turns alone so an unexpected call in a recap cannot replace one.
See `src/llm/openai/completion.rs` and `docs/slash-commands/recap.md`.

`reqwest` honours `HTTPS_PROXY` from the environment; the
agent proxy's custom CA is loaded at runtime from `SSL_CERT_FILE` (or
`ALTER_ZERO_CA_FILE`) and added as an extra trust root, so `rustls` keeps the
build free of system OpenSSL.

### Retrying a failed request (`llm::retry`)

A network hiccup — DNS, TLS, proxy, a dropped connection, or a transient `429`/`5xx`
— otherwise surfaced the raw `request failed: error sending request for url …`
straight to the user and killed the turn. The backend now **retries up to
[`MAX_RETRIES`](../../src/llm/retry.rs) (3) times** before giving up, and shows the
attempt live in the status line (`… · retrying 2/3 · …`, in amber).

The policy lives in the pure, unit-tested [`llm::retry`](../../src/llm/retry.rs):

- **`is_retryable`** — transport failures (`LlmError::Http`) and the transient
  server statuses (`408`, `429`, `500`, `502`, `503`, `504`) retry; a client
  error (`4xx` auth/not-found/bad-request), a decode failure, and a cancellation
  do not (retrying those just fails the same way).
- **`retry_backoff`** — exponential from 500 ms, doubling each retry and capped at
  8 s, so the three retries wait **500 ms → 1 s → 2 s**. Interruptible
  (`sleep_cancellable`), so an Esc/quit during a backoff still reaps within ~50 ms.
- **`next_step`** — retry a retryable failure that **emitted no content yet**
  (`emitted == false`) while budget remains (`attempt < max`), and a
  **transport** failure (`LlmError::Http`) that did — a connection lost
  mid-reply. Restarting a request after bytes have streamed would
  **duplicate** them, so that retry is announced as a voiding one: every
  consumer of `StreamEvent::Retrying` withdraws what the failed attempt
  streamed before the next attempt's first byte (`docs/llm/offline.md` *A
  connection lost mid-reply*). Anything else that fails mid-reply — an
  in-band error frame, a decode failure — is surfaced rather than retried.
- **`run_stream`** — the generic driver `backend.rs::spawn` wraps its one
  streaming attempt in: it announces each retry as a
  [`StreamEvent::Retrying { attempt, max }`](../../src/stream/event.rs), backs off, and
  re-runs the attempt, then sends the terminal `StreamDone` / `Error` (or nothing
  on a cancel). It is generic over the attempt and the sleep, so the whole loop is
  unit-tested with fakes and **no network**.

The loop turns `Retrying` into `App::withdraw_attempt` — taking back whatever the
failed attempt streamed, and purge-rebuilding any of it that had reached
scrollback — and `App::set_retry`, which sets `TurnStatus::retry`; the next
streamed `Chunk`/`ThinkingChunk` clears it (the request recovered). The turn
stays alive throughout.

**A connection that cannot be made at all takes a different policy**
(`docs/llm/offline.md`). A failed send is classified at the one seam that still
has the typed `reqwest` error (`LlmError::transport`): `is_connect()` — DNS,
TCP, TLS, the connect timeout, an unreachable proxy — becomes
`LlmError::Unreachable { host, message }`, the message carrying the whole
cause chain, and `next_step` answers it with `RetryStep::AwaitConnection`: a
`StreamEvent::Offline { host, attempts }` announcement, an `offline_backoff`
of 1 s doubling to a 5 s cap, and another attempt — **not counted** against
`max`, for as long as the outage lasts. The loop shows it as the amber
`Waiting for internet…` verb with an `offline for Ns` clause and a `No
connection to {host}` row under the line. `Error retry` at `0` surfaces it
at once like everything else; the Ollama wire keeps its `ollama serve`
advice for a refused local server.

### Reasoning (`ThinkingSplitter`)

Some providers stream reasoning as a native `reasoning`/`reasoning_content` delta;
others inline it as `<think>…</think>` in the content. `ThinkingSplitter::feed`
normalises both to a `(response_delta, reasoning_delta)` pair. The backend maps a
non-empty reasoning delta onto a `ThinkingStart` (once) + `ThinkingChunk(text)`
stream + `ThinkingEnd` (when the response text resumes), driving the existing
`Thinking for Ns` status.

## Configuration and the dummy toggle

`providers.toml` (the repo root's, embedded as the built-ins) declares the providers; see the file's own
comments for the block shape. Two of its keys change how a provider is *reached*
rather than what it is called, and both degrade to their default on a value this
build doesn't know: `auth` decides which `/login` list the provider appears in
and what the `Authorization` header gets (`docs/providers/copilot.md`,
`docs/providers/chatgpt.md`, `docs/providers/antigravity.md`, `docs/providers/ollama.md` — whose
`optional_key` is the scheme for a server that needs none), and `wire_api`
decides whether requests take the Chat Completions, Responses, Messages,
native-Ollama or Cloud Code shape (`docs/providers/chatgpt.md`, `docs/providers/claude.md`,
`docs/providers/ollama.md`, `docs/providers/antigravity.md`; `docs/providers/xai.md` for the Responses API
as xAI serves it). They are
deliberately independent — how you authenticate and what shape the request
takes are two questions. A third optional key, `api_base_env`, names an
environment variable that replaces the base (Ollama's `OLLAMA_HOST`). The
table is the shipped providers (`a0_venice` — the Agent Zero/Venice proxy —
and `venice`, Venice's own API behind it, `docs/providers/venice.md`; `openrouter`;
`github_copilot`; `chatgpt_codex`; `anthropic` and `anthropic_console`;
`cline` and `cline_pass` (`docs/providers/cline.md`); `antigravity`
(`docs/providers/antigravity.md`); `xai_grok` (`docs/providers/xai.md`),
`meta` and `meta_muse` (`docs/providers/meta.md`), `ollama` and
`ollama_cloud`; and `lmstudio`,
`docs/providers/local-models.md`), with
the user's own `~/.alter-zero/providers.toml` **laid over** them: a block with
a new id adds a provider, one naming a shipped provider changes only the keys
it sets, and every problem in the file is a toast rather than a silence
(`docs/providers/user-providers.md`). `ALTER_ZERO_PROVIDERS_FILE` instead names a file
that stands **alone**, none of the built-ins beside it. A `providers.toml` in
the working directory is never read: a checkout could otherwise point a
stored key at a host of its choosing.

The active backend is chosen at startup — from env, then the **persisted
selection** (`~/.alter-zero/config.json`, written by `/model` — **this working
directory's** entry, or the last selection made anywhere for a directory
launched in for the first time, `docs/config/per-directory-state.md`), then the
file's default — and can be switched live by `/model`. A **resumed**
conversation then brings back the model its own rollout recorded, the
directory's entry being only what a *new* session starts on
(`docs/sessions/session-model.md`; the env pins below still outrank it):

| env var | meaning | default |
| --- | --- | --- |
| `ALTER_ZERO_DUMMY` | truthy (`1`/`true`/`yes`) forces the dummy backend | unset |
| `ALTER_ZERO_PROVIDER` | active provider id | saved selection, then first in the file |
| `ALTER_ZERO_MODEL` | active model id | saved selection, then unset → dummy |
| `ALTER_ZERO_API_KEY` | generic API key (fallback) | unset |
| `<PROVIDER>_API_KEY` | per-provider key, e.g. `OPENROUTER_API_KEY` | unset |
| `ALTER_ZERO_CONFIG_DIR` | the config home (holds `.env` + `config.json`, and the user's own `providers.toml`) | `~/.alter-zero` |
| `ALTER_ZERO_PROVIDERS_FILE` | a provider file that stands **alone** — only its providers, none of the built-ins (`docs/providers/user-providers.md`) | the built-ins + `{config_home}/providers.toml` |
| `ALTER_ZERO_ENV_FILE` | the `.env` key store `/login` reads and writes (and where a rotated ChatGPT refresh token is written back — `docs/providers/chatgpt.md`) | `{config_home}/.env` |
| `ALTER_ZERO_OPENAI_ISSUER` | the auth server ChatGPT Codex's browser and device-code sign-ins talk to — a fork's own, or the smoke suite's local stub (`docs/providers/chatgpt.md`) | `https://auth.openai.com` |
| `ALTER_ZERO_META_ISSUER` | IPv4 loopback server for the Muse device grant and key exchange in local tests (`docs/providers/meta.md`) | unset, uses `https://auth.meta.com` and `https://api.meta.ai` |
| `ALTER_ZERO_CLINE_AUTH_BASE` / `ALTER_ZERO_CLINE_API_BASE` | the two hosts Cline's account sign-in talks to — WorkOS and Cline's own API — a fork's own, or the smoke suite's local stub (`docs/providers/cline.md`) | `https://api.workos.com` / `https://api.cline.bot` |
| `OLLAMA_HOST` / `OLLAMA_HOST_API_KEY` / `OLLAMA_CONTEXT_LENGTH` | the `ollama` provider's host (pointing at it is what configures it), that server's optional bearer, and the mirrored server default window (`docs/providers/ollama.md`) | unset |
| `OLLAMA_API_KEY` | `ollama_cloud`'s key alone — the two Ollama providers read two variables, so one does not configure the other (`docs/providers/ollama.md`) | unset |
| `LMSTUDIO_HOST` / `LM_API_TOKEN` | the `lmstudio` provider's address (a bare `localhost:1234` is completed to its `/v1`; pointing at it is what configures it, and `/login` → Sign in with a local model writes it once the connection test passes) and the token LM Studio's server wants when set to require one (`docs/providers/local-models.md`) | unset |
| `ALTER_ZERO_TEMPERATURE` | sampling temperature | provider/omit |
| `ALTER_ZERO_TOOLS` | falsy (`0`/`false`/`no`/`off`) disables the `bash`/`read`/`write`/`edit` tools (see `docs/tools/tools.md`) | tools on |
| `ALTER_ZERO_SYSTEM_PROMPT` | override the "Alter Zero" persona; empty sends no system prompt. Any non-empty prompt still gets the runtime environment context (date/os/user/cwd, `docs/context/environment.md`) folded on. `--system-prompt` is its flag form and outranks it, and `--append-system-prompt` adds to whichever persona the run has (`docs/context/system-prompt.md`) | persona in `prompts/alter_zero.md` |
| `SSL_CERT_FILE` / `ALTER_ZERO_CA_FILE` | extra CA bundle for the proxy | unset |

**The dummy is the fallback, never a surprise.** The real backend activates only
when `ALTER_ZERO_DUMMY` is unset **and** a provider, a model, and an API key all
resolve — the key being optional for a provider whose `auth` says so (a local
Ollama, `docs/providers/ollama.md`). Otherwise the app uses `DummyAi`. `smoke.sh` sets none of these, so it
always gets the dummy — the canned replies, the `dummy_model_name` footer, and the
scripted tool calls its assertions depend on are untouched.

### The config home: `~/.alter-zero`

The app keeps its per-user state under a **config home** — `ALTER_ZERO_CONFIG_DIR`,
else `~/.alter-zero` (the same base `providers.toml` and the sessions dir already
use), with an absolute `$HOME` on Unix or `%USERPROFILE%` on native Windows.
Without either, there's no implicit credential store: keys come from the
process environment or an explicit `ALTER_ZERO_ENV_FILE`, never `./.env`.
The config home's files are created on first write; write failures do not
kill the TUI.

- **`.env`** — the API-key store the `/login` flow writes (`tui::config::env_file_path`,
  overridable with `ALTER_ZERO_ENV_FILE`). Git-ignored so keys are never committed.
- **`config.json`** — the `/model` selections (`llm::settings::Settings`): one
  entry per working directory under `projects`, over the last selection made
  anywhere at the top level (`{ "provider", "model", … }` — the pre-directory
  file's own shape). A directory you launch in for the first time takes the
  last selection and pins it as its own, so a switch made here stays here
  (`docs/config/per-directory-state.md`).
- **`model-cache/`** — one file per provider, the `/model` picker's kept
  listing, so the picker opens on it instead of on `Loading models…`
  (`docs/llm/model-cache.md`). Safe to delete: a missing file is a list fetched
  again.

Beside them sits one file the app reads and never writes: **`providers.toml`**,
the user's own providers, laid over the shipped ones and re-read whenever
`/login` or `/model` opens (`docs/providers/user-providers.md`).

### Where a key comes from: `.env` persistence

Because `std::env::set_var` is `unsafe` (this crate `forbid`s unsafe), the app
never mutates the process environment. Instead the `.env` file is loaded once at
startup into an in-memory `llm::keystore::EnvFile` map. Key resolution
(`tui::config::resolve_api_key`) checks the **real process env first** (dotenv
precedence — an exported `OPENROUTER_API_KEY` still wins) and falls back to the
`.env` map, so a key set either way is found.

`EnvFile` is a small **pure, tested** `.env` reader/writer: `parse` reads
`KEY=VALUE` pairs (comments, blanks, `export ` prefix, and quotes handled), and
`upsert` rewrites one key **in place** — every other line, comments and all,
preserved — which is what the `/login` flow writes back. Every write of the
store (`EnvFile::update`, and its conditional twin `update_if` that rotated
refresh tokens go through) holds an advisory `flock` on `{store}.lock` beside
it across its read, its merge and its rename: the store is one file for every
variable, replaced whole, so without it a session writing one variable could
read the file before another session's write landed and rename its copy over
it after, bringing back the value that write replaced — a retired refresh
token, which costs a sign-in at the next launch. A write waits at most two
seconds for another's, which takes milliseconds, then goes on without it.
Both the store lock and the per-credential lock explicitly unlock when their
scope ends. A concurrent fork can keep a copy of the file descriptor until
`exec`, even if the descriptor is marked close-on-exec, so closing the original
descriptor alone can leave the lock held past the write or refresh.

### Persisting the model: `config.json`

`llm::settings::Settings` is the pure, tested `config.json` reader/writer
(`{ "provider", "model", … }` at the top level — the last selection made
anywhere, all fields optional so an old or partial file still loads — over a
`projects` map of one `ModelSelection` per working directory). At startup the
**directory's** saved provider/model seed the active selection (env vars still
win): its own entry, or — the first launch there — the last selection, pinned
as the directory's own right then (`tui::config::adopt_selection`). On a
successful `/model` switch the boundary writes the choice back as this
directory's entry *and* the new last selection (`tui::config::save_selection`,
a read-modify-write). So a model picked in a directory is the default on every
later run **in that directory** — and if its key still resolves, the real
backend activates automatically at startup. `docs/config/per-directory-state.md` has
the whole rule and why the two files differ. The pick is recorded a second
time, in the session's own rollout (`docs/sessions/session-model.md`), which is what
`/resume`, `--resume` and `--continue` restore: a resumed conversation runs
on the model it was on, whatever the directory's entry says by then, and
two instances in one directory can each keep their own.

## The inline `/model` picker

Unlike `/resume` (a full-screen alt-screen overlay), `/model` is **inline**: it
grows the bottom live region in place, replacing the composer with its own search
prompt — the shape the user asked for. It is `App::model_picker: Option<ModelPicker>`
(not a `View`), owned in `on_key` like the Ctrl+R search, and special-cased in
`ui::render_live` / `ui::live_height` / `ui::cursor_position`.

Layout (the picker family's page, `docs/architecture/view-flow.md` *A picker's page* —
the top rule, a title over a dim subtitle, the airy codex-style body, then
the bottom rule, with no blank row hugging either rule: the shape of the
user's mock, `docs/architecture/view-flow.md` *The frame hugs its content*):

```
────────────────────────────────────────────────
  Select model                                           (title, the pages' dress)
  Applies to this session and new ones in this directory (what a pick changes, dim)

  ❯ cla                                                  (search prompt, cyan '❯')

  → anthropic/claude-3-haiku [openrouter]                (selected: '→' under the '❯')
    anthropic/claude-3.5-haiku [openrouter]
    claude-opus-4-8-fast [a0_venice] ✓                   (active: ✓)
    (3/12)   ·   loading more…                           (position/total + load status, dim)

    Model Name: Anthropic: Claude 3.5 Haiku              (friendly name, dim)
────────────────────────────────────────────────
```

The window holds seven models (`MODEL_MENU_MAX_ROWS`), the selection riding
its middle; the counter, the `Model Name:` line and a failed provider's
reasons hang under the ids (`MODEL_DETAIL_INDENT`). The subtitle says what
Enter does to the session and to the directory (`docs/sessions/session-model.md`,
`docs/config/per-directory-state.md`).

- Opened by `/model` (`Action::OpenModelPicker`). **Works mid-turn** (updated
  2026-07-08; it used to be rejected like `/resume`): the picker only replaces
  the composer, never the running turn — which streams on its own thread — and a
  switch rebinds only the *next* turn's backend, so there's nothing to race. The
  switch confirmation is a transient toast (`Switched model to {id}` /
  `Can't switch to {id}: …`), not a committed message — a mid-turn switch must
  not split the streaming reply. See `docs/screen/toast.md`.
- **The streaming strip stays above it** (updated 2026-08-08). "Replaces the
  composer" is meant literally: the picker's framed body takes the composer's
  rows plus the band's and the footer's, and *nothing else*. The running tool's
  live cell (its streamed tail included), the `● Thinking…` block, the spinner
  status line, the queued follow-ups and the toast keep their rows **above**
  it. It used to take the whole live region, which hid exactly the turn the
  user opened the picker beside — the reported bug: pressing `/model` while the
  agent was generating blanked the status indicator until the picker closed.
  The fix is the ↓ manager band's, which had the same bug first
  (`docs/tools/background.md`): `ui::layout`'s `strip_above_rows` reserves the strip
  over the picker's own `model_picker_rows`, `view_split` splits the region
  between them (the picker is a `Length` pinned at the bottom, so a terminal
  too short for both squeezes the strip first), and `render_live_with_preview`
  paints the same `render_strip_above` the composer path paints. The cursor
  seat comes from that same split, so it can never drift off the `❯` search
  row. One consequence of the picker owning every key: the running cell's
  delayed `(ctrl+b to run in background)` hint is suppressed while it is open
  (`App::background_hint_elapsed` reads `None` — the permission-prompt rule), since
  Ctrl+B would not reach the runner from inside the picker. The `/login` flow
  and the `/settings` menu are the same view family and behave identically
  (`docs/config/settings.md`).
- **A configured provider is required.** If no provider has a resolvable key
  (or, for a local server, an address — `docs/providers/local-models.md`), the boundary
  skips the fetch and the list area shows a cyan
  `No provider set up yet — run /login to add one` (`ModelLoad::NeedsLogin`)
  instead of offering models the user can't use.
- Otherwise the picker opens on **every configured provider's kept listing**
  at once and fetches only what is old (updated 2026-11-14,
  `docs/llm/model-cache.md`): a list under an hour old is shown and nothing is
  fetched; an older one — or a self-hosted server's, at any age — is shown
  **and** fetched again behind it, the counter saying `refreshing…`; a
  provider with nothing kept is fetched as before. The fetches run **in
  parallel** — one worker thread each (the image-paste pattern), each with
  its own cancel token and a ticket in the session's ledger
  (`model_cache::FetchLedger`) — and **outlive the picker**: an answer that
  is still its provider's live fetch is written to the cache by the loop as
  it lands, a reopen waits on a fetch still out rather than asking again,
  and a `/login` save retires the fetch its credential replaced. They merge
  into a single provider-tagged list (`App::begin_model_round` up front,
  then `App::finish_model_fetch` per answer on a dedicated channel, taken
  only for a provider the open picker is waiting on). A listing **replaces**
  its provider's rows. The picker shows
  `Loading models…` until the **first** provider has rows, then the list —
  growing and re-sorting (by id, then provider; exact `(provider, id)` dupes
  dropped) as the rest arrive. The highlight re-seats on the active model as
  lists land until the user moves or types (`ModelPicker::touched`), then
  rides the row it is on. **Ctrl+R** asks every provider again whatever the
  cache says (not a plain `r`, which has to keep typing into the search), the
  rows on screen staying put until each answer replaces its own, and an open
  picker redraws with no key pressed the second its lists read older, so a
  list that ages past a minute while it is read says so (`updated 1m ago`).
  A **search that matches nothing in the partial list keeps saying
  `Loading models…`** until every provider has answered: a list that is still
  arriving cannot prove a query has no match, and `No matching models` shown
  over one still-fetching provider is a claim the next merge contradicts
  seconds later (typing `chatgpt` before the ChatGPT provider landed read as
  "that model does not exist"). Only once nothing is being fetched — a
  refresh over kept rows included — can the placeholder truthfully settle to
  `No matching models`, which then says how old a kept list is and offers
  Ctrl+R, since the model may have been listed since.
- **Partial results are surfaced, not fatal.** While providers are still fetching
  the counter carries a dim `· loading more…` (`· refreshing…` over kept rows,
  after an `· updated 2h ago` once the oldest list on screen is a minute old);
  a provider whose fetch fails is recorded on its `ModelPicker::lists` entry
  and noted beside the counter as a red `· {provider} unavailable` /
  `· N providers unavailable` — or, when its kept rows are still on screen,
  an amber `· {provider} not refreshed` — the other lists staying put, and a
  dim `· ctrl+r to refresh` closing the row whenever pressing it would change
  something. Only when **every** provider fails (no models at all) does the
  picker go to `ModelLoad::Error`, showing one red `{provider}: {reason}` row
  each over a dim `ctrl+r to try again`.
- **The fetch is memory-bounded** (`docs/performance/memory.md` has the full story and
  the measured numbers; `examples/mem_probe.rs` measures it,
  `tests/model_parse_memory.rs` gates it): `parse_models` holds each record
  as a borrowed `RawValue` slice and decodes **one** record's tree at a time
  (`entry_of`) — materializing the whole catalog at once cost ~10x the body
  in heap blocks glibc never returned, the "RSS never comes back down after
  `/model`" bug — the GET rides the **chat stream's own cached client**
  (`openai::NET_OP_TIMEOUT`, so the session runs one client/pool and the
  picker's fetch warms the connection the next turn reuses), and the body
  read is **capped** (`MODELS_BODY_MAX_BYTES`, 8 MiB — the
  `SHELL_OUTPUT_MAX_BYTES` posture) so a broken endpoint can't balloon the
  worker. The per-record skip is unchanged throughout: a malformed
  aggregator row is dropped, never fatal.
- Type to filter (case-insensitive substring over `id`, provider, and name),
  `↑/↓` move wrapping at the ends, PgUp/PgDn/Home/End jump, `Enter` selects →
  `Action::SelectModel { provider, id }`, `Esc` clears the query then closes,
  `Ctrl+C` closes, `Ctrl+R` refreshes every list (`Action::RefreshModels`,
  `docs/llm/model-cache.md`). A **bracketed paste** extends the filter too
  (`App::paste_into_model_filter`, routed from the loop's `Event::Paste` arm):
  a model id is copied from a provider's dashboard far more often than it is
  typed. It was previously swallowed outright — dropped to keep it out of the
  composer draft underneath the picker, which left the key doing nothing at
  all; routing it to the filter keeps that draft untouched *and* makes paste
  work. Whitespace runs flatten to single spaces (a copied id drags a trailing
  newline) and an all-blank paste is a no-op, like the `/login` provider step
  and the `/resume` search — but it appends **flush**, with no space
  separator, because a model filter matches one id: pasting the tail of a
  half-typed id has to complete the token, not start a new word. The ✓ marks the active `(provider, id)` — the boundary passes
  the active provider via `App::set_active_provider`, so a shared id across
  providers marks only the row actually in use. The list **keeps the highlight
  centered** (`ui::centered_window`): on a long list the selection rides the
  middle row so the models above *and* below it stay in view, sliding to an edge
  only when the list runs out on that side (near the top/bottom). The `/login`
  provider list and the `/resume` session picker scroll the same way.
- On select, the loop rebuilds the backend for the new provider/model, updates the
  footer (`App::set_session_info`), and **persists the choice to `config.json`**
  (so it's the default next run — in this working directory,
  `docs/config/per-directory-state.md`), then collapses the picker. The picked entry's
  **reasoning capability** rides the selection (`Action::SelectModel`'s
  `reasoning`), seeding the Ctrl+T thinking-mode cycle — and the persisted
  settings carry the thinking state beside the selection. See
  `docs/llm/reasoning.md`.

- The picker opens on **a title over a dim subtitle** (updated 2026-11-06; it
  had been headerless since the old "Showing models…" banner was dropped) —
  `Select model` over what a pick changes — then a gap and the `❯` search
  line; the selection marker is `→`, at the frame's inset under the `❯`.
- The counter + `Model Name:` rows show **only when a real model is highlighted**.
  A **placeholder** state (`Loading models…`, a red error, the `/login` hint, or
  `No matching models`) has no counter or name, so those rows collapse away and
  the placeholder closes the page against the bottom rule — the box hugs the
  placeholder instead of leaving a band of blank rows (`model_has_detail`,
  branched inside the `model_view_lines` builder — the picker is a
  content-driven framed body now, its height the built line count, painted
  bottom-anchored with the skipped top flowing into scrollback like every
  framed view; `docs/architecture/view-flow.md`). The `/login` provider step
  follows the same rule: with no provider matched its counter takes no row, so
  one gap carries `No matching providers` to the hint.
- On a terminal too short for the page (seventeen rows with seven models
  listed), `model_view_lines(picker, width, height)` builds the family's
  **compact** page instead (`docs/architecture/view-flow.md` *A page that sheds rows
  before it flows*): three models between the reserved `↑ N more above` /
  `↓ N more below` slots, the counter and the failed providers' rows
  yielding, under the header while it fits (twelve rows) and without it a row
  shorter. The picker has no hint row, so the compact page keeps the
  highlighted model's `Model Name:` line where its siblings keep their hint —
  the same nine-row shape once the header has gone:

  ```
  ────────────────────────────────────────────────
    ❯

    → stub/model-00 [stub]
      stub/model-01 [stub]
      stub/model-02 [stub]
    ↓ 9 more below
      Model Name: Stub: Model 0
  ────────────────────────────────────────────────
  ```

  Bottom-anchoring the whole page there flowed the search line and the
  highlighted model into scrollback. On a terminal shorter still the compact
  page sheds what is left one row at a time and never its search line
  (`docs/architecture/view-flow.md` *Below the compact page*) — the `↑`/`↓` pair, the
  rules, the rows down to the highlighted model, the name line —
  and a placeholder page (loading, an error, no match) puts its placeholder
  in the list's place and sheds the same way, keeping what was typed; the
  cursor's seat finds the search line in the built page (`view_prompt_row`).
  `smoke.sh` Phase 139 opens the picker over a stub provider's twelve models
  on a 12-row terminal and on 7.

### Styling

All picker styling is centralized in `ui/theme.rs`'s `MODEL_*` consts: the
`MODEL_TITLE` / `MODEL_SUBTITLE` header, the cyan `❯` prompt and selection
accent (reusing `menu_selected_color()`), the dim provider tag / counter /
model-name, the `→` marker and the `MODEL_DETAIL_INDENT` the detail hangs at,
the `✓` active mark, the cyan `MODEL_LOGIN_HINT`, and `MODEL_MENU_MAX_ROWS`.
Retheme there.

## The inline `/login` onboarding flow

`/login` collects a provider API key and saves it to `.env` so it persists across
runs — the "onboarding" the user asked for. Like `/model` it is **inline**
(`App::key_onboarding: Option<KeyOnboarding>`, not a `View`), replacing the composer
in place; unlike it, it is a multi-step flow, rooted at three ways in under a
`Select login method` title — **Sign in with an account**, **Sign in with an
API key**, **Sign in with a local model** — whose lists partition the provider
table by `auth` (a sign-in, a pasted key, a key that is optional).
The API-key half is below; the subscription half is its own bullet, and the
local half — a server's address, **tested before it is saved** — is
`docs/providers/local-models.md`.

**Step 1 — pick a provider** (a filterable list with no title;
`KeyStep::Provider`):

```
────────────────────────────────────────────────
  ❯ agent                                                (filter, cyan '❯')

  → Agent Zero API · ✔ configured                        (selected '→'; green ✔ = a key resolves)
    OpenRouter · ◯ unconfigured                          (no key yet; the word stays dim)
    (1/2)                                                (position/total, dim)

  Keys are saved to ~/.alter-zero/.env                   (dim hint — the real path)
────────────────────────────────────────────────
```

**Step 2 — enter the key** (masked; `KeyStep::Key`):

```
────────────────────────────────────────────────
  Enter your OpenRouter API key                          (periwinkle #96a0d5, names the provider)

  One key for hundreds of models from every major        (the file's `description`, wrapped)
  lab — OpenAI, Anthropic, Google, Meta and more —
  billed from a single balance.
  Create a key at https://openrouter.ai/…/keys           (the file's `api_key_url`, an OSC 8 link)

  ❯ ••••••••••••••••••••                                 (masked field, cyan '❯')

  Enter to save · Esc to go back                         (dim hint)
────────────────────────────────────────────────
```

- Opened by `/login` (`Action::OpenKeyOnboarding`). **Works mid-turn** like
  `/model` (updated 2026-07-08) — and, like it, replaces the composer *only*,
  keeping the streaming strip above itself (updated 2026-08-08; see the
  picker's own bullet): saving a key never touches the running turn. The
  boundary builds the provider rows so the ✓ reflects real env / `.env` key
  resolution (`provider_choices`) and injects the `~`-relative `.env` path the
  provider-step hint names. The save confirmation is a transient toast
  (`Saved {ENV} — run /model to use {provider}`), not a committed message. See
  `docs/screen/toast.md`.
- **The four list steps** (method, subscription, provider, local) share one grammar:
  type-to-filter (id/name substring), `↑/↓` move wrapping at the ends,
  PgUp/PgDn/Home/End jump, `Enter` activates the highlighted row (on the
  provider step, its index is pinned so the filter can't reorder it out from
  under you), `Esc` clears the filter then steps *back* — the method step,
  being the root, closes instead — and `Ctrl+C` closes from anywhere. Every
  step change resets the shared filter and selection, so a list always opens at
  the top with a clean query.
- **Every row says whether it is configured** — `{name} · ✔ configured` when a
  key or token already resolves, `{name} · ◯ unconfigured` when none does
  (`login_row`, `LOGIN_CONFIGURED` / `LOGIN_UNCONFIGURED`). Both halves are
  spelled out on purpose: the row used to carry a green ✓ when configured and
  *nothing at all* when not, so the one question a sign-in list is opened to
  answer was answered by the absence of a mark. **Only the `✔` is coloured** —
  the green the `/model` picker's ✓ wears, because the mark is what the eye
  hunts for down a column of names — while its word, the `◯`, and the ` · `
  ahead of them stay dim: a status is a fact about a row rather than an alert,
  and colouring the whole tail made a list of facts read as a column of them.
  The method root's three rows carry no status at all (`status: None`) — they
  are the question, not something that can be configured.
- **No list carries a title** (updated 2026-09-03). The subscription and
  provider steps used to repeat the method row that opened them as a cyan
  heading (then `Use a subscription` / `Use an API key`); it said nothing the
  rows and the hint below them don't, and it cost every row two lines of a
  region already sharing the terminal with a running turn. All the lists are
  one shape now — the rule, then the `❯` filter straight under it. **The root
  asks its question in words instead** (updated 2026-11-06): `Select login
  method` over its three rows, no `❯` filter and no `(n/total)` counter —
  three rows are a question, not a list to search, so typing there does
  nothing and the cursor hides, the sign-in method choice's rule
  (`docs/providers/copilot.md`).
- **The remaining titles wear the pages' one title dress** — bold, washed in
  the active theme's banner gradient (`ui::header::page_title_line`,
  `docs/rendering/theme.md`) — the sign-in page's `Sign in to {provider}` and the key
  step's `Enter your {provider} API key`, so the flow's headings read as one
  with every other page's.
- **The subscription half** (`KeyStep::Subscription` → `KeyStep::Device`,
  with `KeyStep::SigninMethod` between them for a row that offers two ways
  in) is a provider sign-in rather than a secret to paste — GitHub Copilot's
  device code (`docs/providers/copilot.md`), Cline's WorkOS device code
  (`docs/providers/cline.md`), xAI Grok and Meta Muse's device codes
  (`docs/providers/xai.md`, `docs/providers/meta.md`), ChatGPT Codex's browser PKCE **or** its device code for
  a headless machine (`docs/providers/chatgpt.md` — Enter on that row opens a titled
  two-row choice, `Browser login (default)` / `Device code login (headless)`,
  before any page), or Anthropic's Console PKCE (`docs/providers/claude.md`), the row's
  `SubscriptionChoice::kinds` (the first the default) naming which
  `SigninKind` pages it can open. All of them end in the same `.env` store,
  under the provider's own `api_key_env`, which is what makes the fork cheap:
  `/model`, the ✓ marks, the capability probe and the next launch need no
  second mechanism. The two browser flows are the *same page* — a link and a
  wait — so they share `SigninKind::BrowserLink` and differ only in their
  constants; and ChatGPT's device code lands on the very page Copilot's and
  Cline's do.
- **Key step**: printable keys and Backspace edit the key, a **bracketed paste**
  (`App::paste_into_key_onboarding`) appends it with whitespace/newlines stripped
  (API keys are always pasted), `Enter` saves a non-empty key
  (`Action::SaveApiKey { provider, env_var, key }`) and closes, `Esc` steps *back*
  to the provider list, `Ctrl+C` closes. The field is masked to `•` glyphs — the
  plaintext key never touches the screen. The prompt names the provider, avoiding
  a doubled "API" when its name already ends in it (`login_key_prompt`).
- **The key step introduces the provider it is asking for** (added 2026-09-03):
  between the title and the field sit the provider file's own `description` and
  a `Create a key at {api_key_url}` line (a local server's page reads `Install
  it from …` instead, since it has no key to create — `docs/providers/local-models.md`).
  Both are dim,
  the URL a real OSC 8 hyperlink like every other URL this flow shows
  (`docs/rendering/links.md`), and the block **wraps rather than clips**: a description
  that stops mid-word explains nothing and a truncated link opens nothing,
  while the page's height is its own line count so a continuation row costs
  only itself (`docs/architecture/view-flow.md`). A provider the file describes in no words
  gets exactly the page it had before — the block is omitted whole, never left
  as a band of blanks (`provider_about_lines` over the shared `login_page`
  block-joiner). The `description` also steers the provider list's
  type-to-search, as it already did the subscription list's, so `claude` finds
  **Anthropic** — and, on the local list, `local` finds **Ollama**.
- **The `❯` row is found, not counted.** The key field used to sit on a
  constant row, which stopped being true the moment a description of the
  terminal's own width moved in above it, so `cursor_position` reads the row
  back out of the page the paint just built (`view_prompt_row`, the
  `menu_marker_seat` rule) instead of a `LOGIN_KEY_INPUT_ROW` that could
  drift from it.
- The four list steps (the method root, the subscriptions, the providers, the
  local servers) share one page builder, and on a terminal too short for it they build the
  family's **compact** page (`docs/architecture/view-flow.md`): the filter, three rows
  between the reserved overflow slots and the key hint, the counter and the
  `Keys are saved to` note yielding. The provider list is fifteen rows with
  the built-in catalog, and bottom-anchoring it on twelve flowed the filter
  and the highlighted provider into scrollback. The root, with no filter,
  sheds the same rungs with its title in the filter's seat — its gaps and
  rules first, so seven rows still hold the title and all three ways in. On
  a terminal shorter still the compact page sheds
  what is left one row at a time and never its filter line (`docs/architecture/view-flow.md`
  *Below the compact page*), a filter matching nothing putting its
  placeholder in the list's place. The key step, the sign-in pages and the
  local server page keep their one shape — their field or their wait sits at
  the bottom, which the anchor already keeps on screen.
- On save, the loop `EnvFile::upsert`s the key into `~/.alter-zero/.env` (creating
  the config home first), refreshes its in-memory copy (so the next `/model`
  fetch/switch resolves it immediately), and commits a
  `Saved {ENV} to {path} — run /model to use {provider}` system notice. It does
  **not** auto-switch the model: the user picks one with `/model`, which now finds
  the key.

### Styling

The `/login` flow reuses the `/model` picker's colours (indent, cyan `❯` prompt /
selection, dim meta, green ✔/✓, `→` marker) plus the
`LOGIN_*` strings and geometry consts in `ui/theme.rs` — the root's
`LOGIN_METHOD_TITLE`, the row's
`LOGIN_STATUS_SEP` / `LOGIN_CONFIGURED` / `LOGIN_UNCONFIGURED`, the key step's
`LOGIN_KEY_URL_PREFIX` / `LOGIN_HOST_URL_PREFIX`, and the periwinkle
`LOGIN_KEY_PROMPT_COLOR` (`#96a0d5`) that names the provider on the key step.
Retheme there.

## Known limitations (v1)

- ~~Token counts remain an app-side estimate; the OpenAI streaming protocol's
  final `usage` block is not surfaced through `StreamEvent`.~~ **Fixed**: every
  request asks for `stream_options.include_usage`, the final usage frame rides
  `StreamEvent::Usage`, and the live tally snaps to the provider's own
  accounting (the app-side estimate still ticks between frames). Requests are
  also shaped for **prompt caching** — explicit `cache_control` breakpoints
  where needed, cache-affinity keys everywhere — see `docs/llm/prompt-caching.md`.
- Switching models mid-session does not rewrite the already-recorded `/resume`
  session-meta `model` field (it names the model the file was started with).
- **Tool calling is now implemented** (was future work): the real backend offers
  the model `bash`/`read`/`write`/`edit` and runs them in an agentic loop. See
  **`docs/tools/tools.md`**. Assistant text and reasoning still stream as before; the
  `!` local shell and the dummy's scripted tools are unaffected. (Finished tools
  are replayed to the model on later turns in the provider-native
  `tool_calls`/`tool` format — the same protocol the live loop streams — see
  `docs/context/context.md`.)
- ~~The picker fetches models when opened (no cache); a slow provider shows
  `Loading models…` until the response lands.~~ **Fixed**: the picker opens
  on each provider's kept listing and fetches only what is an hour old, a
  self-hosted server's list always, and everything on Ctrl+R — see
  `docs/llm/model-cache.md`. A provider with nothing kept yet (the first open,
  or after a `/login` save dropped its list) still shows `Loading models…`
  until it answers.
- **A dead-silent connection takes up to `NET_OP_TIMEOUT` (120 s) to fail.**
  The per-operation timeout is a stall detector sized for the slow-but-alive
  cases (a vision request's multi-megabyte upload, a provider sitting on the
  headers or between tokens), so a connection that goes quiet *without* dying
  is only declared failed once it elapses. Interrupting is never blocked on
  it: Esc/quit is acknowledged within ~50 ms (the drain's cancel poll), the
  turn ends immediately, and the detached transport thread winds down on its
  own — at its next channel send, or after at most one op-timeout if parked on
  the silent socket. A failure before any content streamed retries as usual
  (`llm::retry`; a connection that cannot be made at all is waited for
  instead, `docs/llm/offline.md`); one after content is surfaced, never retried
  (a retry would duplicate the streamed text).
- A `429`'s `Retry-After` (and OpenRouter's rate-limit reset headers) are not
  read; a rate-limited retry waits the standard exponential backoff instead.
- The `ThinkingSplitter`'s inline-tag path and a provider's *native* `reasoning`
  field are handled independently; a single completion that mixed inline
  `<think>` tags **and** native reasoning deltas could misorder a buffered tag
  fragment. No real OpenAI-compatible provider does both in one response, so
  there's no realistic trigger; `flush()` still guarantees the text is never
  lost, only (in that impossible case) reordered.
