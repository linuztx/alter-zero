# llama.cpp — `llama-server` as a provider

[llama.cpp](https://llama.app) runs GGUF models on your own machine, and its
`llama-server` serves them over an OpenAI-compatible API. It ships as a local
provider beside Ollama and LM Studio, signed in to the same way
(`docs/providers/local-models.md`): `/login` → **Sign in with a local model** →
**Llama.cpp** → Enter. The provider's name takes a capital, as its neighbours' do;
the project it is named for is written llama.cpp.

```bash
llama-server -hf ggml-org/gemma-4-E4B-it-GGUF --ctx-size 32768   # one model
llama-server --models-dir ~/models --ctx-size 32768              # a router
```

What this page says of the server was checked against its source and a running
build of 2027-01-01 (`1642219`). Nothing here starts, downloads or manages a
server: the app talks to one you run.

## The block

```toml
[providers.llamacpp]
name = "Llama.cpp"
api_key_url = "https://llama.app"
auth = "optional_key"
api_key_env = "LLAMACPP_API_KEY"
api_base_env = "LLAMACPP_HOST"
reasoning_param = "reasoning_effort"

[providers.llamacpp.kwargs]
api_base = "http://127.0.0.1:9931/v1"
```

- **The port is 9931**, the server's default since October 2026. A build from
  before that listens on **8080**, which the description says on the `/login`
  page, over the field where the other port is typed. Trying both was left
  out: 8080 is every other dev server's port too.
- **`LLAMACPP_HOST`** holds the address, in LM Studio's grammar
  (`docs/providers/local-models.md` *The address grammar*): `gpu-box` is
  `http://gpu-box:9931/v1`. llama-server's own `LLAMA_ARG_HOST` is where it
  *binds*, so it is not read.
- **`LLAMACPP_API_KEY`** holds the key of a server started with `--api-key`.
  llama-server reads its own from `LLAMA_API_KEY`, and the app does not: Meta's
  hosted Llama API keeps its key under that name too, and a key that resolves
  counts as configured, so setting one up would have `/model` ask a server
  nobody runs, with somebody else's key. The two Ollama providers shared a
  variable once, and that is what happened (`docs/providers/ollama.md`).
- **The wire is chat completions**, with nothing of its own: tool calls,
  streamed usage, `prompt_cache_key` and `reasoning_content` are all shapes
  the client already speaks.

## What `/model` lists

`GET /v1/models`, read per record like every provider's (`src/llm/models.rs`),
then `/props` for what only it knows. A record is llama.cpp's when its
`owned_by` is `llamacpp` (`llamacpp::is_record`), never by the provider's id,
so a user's own block over a `llama-server` reads the same.

- **The id is the model's file name.** A server started with `-m` names its
  model by the path it was loaded from
  (`/home/me/models/Qwen3.5-2B-Q4_K_M.gguf`), which filled the picker's row
  and the footer. Running one model, it answers a request for any name, so
  the row is called `Qwen3.5-2B-Q4_K_M`: no folders, no `.gguf`, and no
  `-00001-of-00006` on a split model (`llamacpp::model_id`). A name the
  server was given, by `--alias` or `-hf`, is kept, and so is every name on a
  router, which picks the model to load by it.
- **The window is the one in force**: `meta.n_ctx`, what one request may fill.
  For a router's model that is not loaded it is `context_length`, what the
  router will start it with, where `status.args` has a `--ctx-size`. Without
  one that number is the trained maximum, which the server cuts to what fits in
  memory as it loads the model, so the window is unknown until then
  (`llamacpp::sets_window`). `meta.n_ctx_train` is the most the model was
  trained for and is never read: the gauge would claim 262k right up to the
  server's refusal at 32k.
- **Image input** is `architecture.input_modalities`, which has `image` in it
  when a projector (`--mmproj`) is loaded.
- **Only models that can answer a chat are offered.** A router lists one
  still `downloading` or left `incomplete`, and models that answer in
  something other than text (`output_modalities` of `audio` or `decisions`).
  An embedding model says it answers in text, so it is listed.

### `/props`

Whether a model can think, and how it is told to, is in its chat template
(the one for requests with tools, where a model has two), which the server
reports on `/props`. That page sits beside `/v1`, not under
it (`llamacpp::props_url`), and keeps a server's `--api-prefix`.

- **One model:** `/props`.
- **A router:** `/props?model=…&autoload=false`, for a model that is `loaded`
  or `sleeping`. One that is neither is not asked about: it has no props, and
  reading a list must never load a 20 GB model. Its thinking is **unread**
  (*Thinking*, below).
- **A 401 or 403 is the listing's failure.** Older builds list their models to
  anyone and keep the chat behind `--api-key`, so `/v1/models` alone passed
  `/login`'s test without asking for the key, and every turn then failed.
- **A 404 is an answer**: a proxy that exposes only `/v1`. The rows stand,
  with no thinking offered. Any other failure keeps the rows and leaves the
  thinking unread.
- It also fills in the window and image input of a build whose listing does
  not carry them yet.

## Thinking

llama-server takes the level as a top-level `reasoning_effort` and hands it to
the chat template; `none` turns the template's `enable_thinking` off. It reads
no `reasoning` object, which is why the block sets `reasoning_param`
(`docs/llm/reasoning.md`). What Ctrl+T and `/effort` offer is what the template
can act on (`llamacpp::Props::reasoning`):

| the template | offered |
| --- | --- |
| names its levels (`reasoning_effort_levels`, gpt-oss) | those levels |
| takes a level and the build doesn't say which (before October 2026) | low, medium, high |
| has an `enable_thinking` switch, or lists `none` (Qwen, GLM, Gemma) | Off as well, or On and Off alone |
| neither | nothing: every mode would render the same prompt |

- **Off is offered only where it works.** gpt-oss has no switch, and a level
  its template rejects is a 400.
- **On sends nothing**, which is the model's own default.
- **A router's unloaded model is unread** (`ReasoningSupport::unread`): On and
  Off, marked as not known yet, so the session asks again once a turn has had
  it loaded (*Facts that move*). The thinking read of a model stands when the
  router later puts it to rest (`reasoning::stands`); its window and image
  input are still the listing's.
- **A block of your own that sends the `reasoning` object** (the default for
  a block with an id of its own) is offered no levels, since the server would
  ignore them. Add `reasoning_param = "reasoning_effort"`.

## Facts that move

A turn can have a router load its model, and you can restart the server with a
larger window or another model while the session is open. The session reads the
listing again at every launch and after every turn
(`docs/providers/local-models.md` *Facts that move*), so the gauge,
auto-compaction and Ctrl+T follow without a trip through `/model`. So does the
next request: a level the new template doesn't take is no longer sent, and
pictures are left out or sent as the projector comes and goes.

## When it refuses

The sentences are `llm::local`'s (`verdict` on the `/login` page,
`refusal_advice` in a session):

| the server says | the app says |
| --- | --- |
| 503 `Loading model`, until the model is in memory | `Llama.cpp at 127.0.0.1:9931 is still loading its model — wait a moment, then try again.` A turn retries for a few seconds before it says so |
| 400 `exceed_context_size_error`, naming both counts | `{model} is running with a context window of 4096 tokens, too small for this conversation — restart llama-server with a larger one (--ctx-size 32768), then try again.` |
| 401 | `Llama.cpp at 127.0.0.1:9931 wants an API token — run /login to enter it.` |
| nothing: it is not running | `Nothing is answering at 127.0.0.1:9931 — is Llama.cpp's server running?` |

An overflow is known by its words as well as its type, since an error frame
inside a stream arrives as the message alone. The counts are read from the
message, or from `n_ctx` and `n_prompt_tokens` beside it, where the builds of
October 2025 put them. The size named is the prompt and half as much again,
rounded up to a power of two, and never under 32,768: an agent's instructions
and tools are several thousand tokens before the first message.

## Upgrading

Before it shipped, llama.cpp was `docs/providers/user-providers.md`'s own
example of a block to write. That block now patches the shipped one, and works
as it did: the address in it counts as pointing at the server
(`Provider::pointed_at`), so `/model` lists it with no trip through `/login`.
A key saved for it is still read, and it gains the thinking modes.

## Where the code is

- **`src/llm/llamacpp.rs`** (pure): a record's id, window and whether it can
  chat; which props to ask for (`listed`); what they say (`Props`).
- **`src/llm/models.rs`**: the record helpers in `entry_of`, `is_callable` and
  `context_window_of`; `read_llamacpp_props`, which asks.
- **`src/llm/local.rs`**: the sentences above.
- **`src/llm/config.rs`**, `providers.toml`: the block, `pointed_at`,
  `facts_move`.
- **`src/llm/reasoning.rs`**: `ReasoningSupport::unread`, `stands`.
- **`src/tui/models.rs`**: `refresh_model_facts`, `apply_probe`.

## Testing

The listing, `/props`, the ladder each template gives and the sentences are
unit-tested on bodies trimmed from a real server, over a loopback stub where
requests are counted. `smoke.sh` Phase 225 drives the real binary against six
stubs: a server still loading, one model, one behind a key whose listing is
public, a router, one whose window is full, and one restarted with other
abilities.

`tests/live_llamacpp.rs` runs the production pipeline against a real server:
the listing, thinking on and off, a tool round, an image, an overflow, a
guarded server and a router's first load.

```bash
llama-server -m model.gguf --mmproj mmproj.gguf --ctx-size 32768
cargo test --test live_llamacpp -- --ignored --nocapture
```

Use a model of 2B or more: a 0.8B one left to think in a 4k window never
stopped, which is the model's limit rather than the wire's.

## Known limitations

- **The window is the server's.** The wire cannot ask for one, as Ollama's
  `num_ctx` can, so a server started small stays small until it is restarted.
- **A server restarted with another model keeps the old name** in the footer.
  Running one model, it answers whatever name it is sent, so nothing fails;
  run `/model` to pick the one it runs now.
- **An embedding model is listed**, since its record is a chat model's.
- **A cold router load is bounded by the request timeout** (120 s without a
  byte, then the retries): a model that takes longer to load is better loaded
  first.
- **WebP images** need a llama.cpp built with ffmpeg. PNG, JPEG and GIF don't.
