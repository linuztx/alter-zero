# Signing in: subscriptions, API keys, and GitHub Copilot

`/login` used to ask one question — *which provider's key are you pasting?* —
because every provider it knew took a pasted key. GitHub Copilot doesn't: it is
a **subscription** you sign in to, through GitHub's device flow, and what comes
back is a token the user never sees, let alone types. So the flow gained a root
step that asks the prior question first, and a second half behind it.

```
/login
  ├─ Sign in with an account ──► GitHub Copilot ──► device code ──► (approved)
  │                         ├──► ChatGPT Codex ──► browser | device code ──► (approved)   docs/providers/chatgpt.md
  │                         ├──► Meta Muse ──► device code ──► (approved)                 docs/providers/meta.md
  │                         └──► Anthropic Console ──► browser ──► (approved)              docs/providers/claude.md
  ├─ Sign in with an API key ──► Agent Zero API / Meta / Venice / OpenRouter / … ──► paste the key
  └─ Sign in with a local model ──► llama.cpp / LM Studio / Ollama / … ──► an address, tested       docs/providers/local-models.md
```

Both halves end in the **same place**: a secret in `~/.alter-zero/.env` under
the provider's `api_key_env`. That is the whole reason the split is cheap —
`/model`, the capability probe, the configured marks, the startup key resolution
and the next launch all keep working with no second mechanism to teach them.

## The pages

One `KeyOnboarding` (`src/app/login.rs`) and one frame, the pickers' own: the
two questions below, the lists they lead to (`docs/llm/llm.md`), the sign-in
page, the key page and the local server page (`docs/providers/local-models.md`).
**Every title wears the pages' one title dress** — bold,
washed in the active theme's banner gradient (`ui::header::page_title_line`,
`docs/rendering/theme.md`) — so the flow's headings read as one with every other
page's, and follow `/theme` like the banner does. On the questions, the lists
and the forms one dim line under it says what a choice changes or where it is
saved, so stepping from one to the next moves nothing above the rows.

### `KeyStep::Method` — the root

```
────────────────────────────────────────────────────────────────────────────
  Select login method
  Connect a model provider for all directories

  ❯ 1. Sign in with an account      ✔ 6 configured
    2. Sign in with an API key      ✔ 1 configured
    3. Sign in with a local model   ◯ unconfigured

  Anthropic Console, ChatGPT Codex, ClinePass, GitHub Copilot and 3 more

  ↑↓ navigate  enter select  esc close
────────────────────────────────────────────────────────────────────────────
```

The question in words over its three answers — `Select login method`, the
sign-in method choice's own phrasing (`Select ChatGPT Codex login method`,
`docs/providers/chatgpt.md`), so the flow's two questions read alike and share
one builder (`question_page_lines`). "Account" rather than "subscription": the
list it opens signs in to accounts, and an Anthropic Console account bills per
token with no plan at all.

- **The answers are numbered, `❯` on the highlighted one** — every menu's row
  (`archive_view::answer_line`), since there is no search line for the `❯` to
  be confused with. ↑/↓ wrap, Enter takes the highlighted answer, and a digit
  takes the one it numbers at once (`App::on_key_login_question`). **No filter
  and no counter**: three rows are a question, not a list to search, so other
  typing and pasting do nothing and the cursor hides, seated on the
  highlighted answer (`ui::cursor_visible`, `layout::menu_marker_seat`). Esc
  closes: this is the root.
- **Each answer says how many of its own are configured**, in one column past
  the widest label, and **the line under them names what the highlighted one
  signs in to**: as many names as the row holds, the rest counted
  (`names_that_fit`). The labels alone left "is my ChatGPT plan an account or a
  key?" to be found by opening one list and then the other. Both are read off
  the lists themselves (`KeyOnboarding::method_choices`), so the root can never
  disagree with what it opens. A provider file of one's own that declares
  nothing for an answer says so there: `None in your provider file`.
- **A narrow terminal gives up the statuses' words, then their marks**, before
  it cuts a label. A short one drops the names, then sheds its header, its
  gaps and its rules before the title or an answer
  (`model_view::compact_page`, the title in the search line's seat —
  `docs/architecture/view-flow.md`).

### `KeyStep::Subscription`

```
────────────────────────────────────────────────────────────────────────────────
  Select account
  Sign-ins are saved to ~/.alter-zero/.env for all directories

  ❯ Search by name or description

  → Anthropic Console    ◯ unconfigured    Anthropic Console
    ChatGPT Codex        ✔ configured      Sign in with your Anthropic account
    ClinePass            ✔ configured      (billed to your API org)
    GitHub Copilot       ✔ configured
    Google Antigravity   ✔ configured
    Meta Muse            ✔ configured
    xAI Grok             ✔ configured
    (1/7)

  ↑↓ navigate  enter sign in  esc back
────────────────────────────────────────────────────────────────────────────────
```

The provider list's page and row (`docs/llm/llm.md`): the name and its
**configured status**, resolved the same way, because a subscription's token
lives in the same store. The file's `description` stands beside the list for
the highlighted row alone. Trailing every name with it, as both lists once
did, pushed the names apart from each other; showing it nowhere, as they did
after that, hid the one sentence that matters before Enter — that an
unofficial sign-in is one, and which plan pays for it.

### `KeyStep::Device`

```
────────────────────────────────────────────────────────────────────────
  Sign in to GitHub Copilot

  Visit https://github.com/login/device            (dim — the code is the
  and enter this one-time code                      bright thing on the page)

     ╭─────────────╮
     │  C363-262E  │
     ╰─────────────╯

  Waiting for approval… · expires in 14:11

  c copy code  esc cancel
────────────────────────────────────────────────────────────────────────
```

…and, while the code is still being requested, exactly this — no rows held
open for content that does not exist yet, and no key offered that would do
nothing:

```
────────────────────────────────────────────────────────────────────────
  Sign in to GitHub Copilot

  Requesting a code…

  esc cancel
────────────────────────────────────────────────────────────────────────
```

- **No browser is launched.** The URL is text the user opens themselves. A TUI
  that shells out to `xdg-open` is guessing at a desktop it may not be on (an
  SSH session, a container, a headless box), and the failure mode — a stray
  process, or a browser opening on the *wrong machine* — is worse than a URL
  the user can click in any modern terminal anyway.
- The URL and the sentence under it are **dim**. The one thing on this page the
  eye should land on is the code in its box; an accented URL competed with it,
  and the URL is an instruction rather than a choice.
- The box is the boxed pages' (`donate_view::value_box`), **sized to the
  code**, so a provider that issues a longer one still gets a snug frame, and
  one wider than the terminal wraps inside it. Its border is the accent while
  the code is good for something and the frame's own colour after a failure.
- The page is built as **blocks joined by exactly one blank row, an empty block
  contributing nothing**. Two of the four only exist once GitHub has answered —
  before that there is no URL to name and no code to box — and reserving their
  rows anyway left a band of blanks under the title while the page did the one
  thing it says it is doing. Waiting for the code is therefore just title, gap,
  status, gap, hint between the rules, none of them padded
  (`no_device_page_ever_stacks_two_blank_rows`, the list pages' own rule
  applied to the page whose content genuinely comes and goes, and
  `docs/architecture/view-flow.md` *The frame hugs its content*).
- `c` copies the code through `/copy`'s own clipboard path (arboard, then the
  user's terminal, `docs/slash-commands/copy.md`); only the confirmation differs, because
  "Copied last message" would be a lie here. The hint offers it while there is
  a code to use (`DeviceLogin::copy_target`): not before one has arrived, nor
  after a failure, when the page's one key is `esc back`.
- The countdown is a **boundary clock read**, injected per draw
  (`App::set_device_remaining`) exactly like the status line's elapsed — the
  pure core never reads a clock.
- It redraws **once a second, on its own chain** (`DEVICE_TICK_INTERVAL`),
  deliberately *not* the status animation's 32 ms one. An `mm:ss` countdown
  changes once a second; the 32 ms chain redrew it thirty times as often, and
  every frame carries a cursor `Hide` and a re-seat, which is what a terminal
  with a cursor-trail animation (kitty and kin) renders as a permanent shimmer
  over the page. Measured with `tmux pipe-pane` over three seconds of an open
  device page: **90 cursor-hide escapes → 3**, 2520 bytes → 84.
- The **cursor is hidden** here (`ui::cursor_visible`): the page is a wait, not
  a field. It parks at the frame's first content row (`DEVICE_CURSOR_ROW`),
  because a hidden caret is still *seated* somewhere and a trail animates
  toward the seat — the code box is the one place on the page that must not
  have anything painted over it, and its row moves when the page grows from
  the waiting shape to the full one.
- A failure **replaces the wait line, in red, with the page still up** — closing
  on the error would take the explanation away with it. Only Esc takes it down,
  back to the subscription list with the account it was for highlighted.

### `KeyStep::Provider` / `KeyStep::Key`

The API-key half (`docs/llm/llm.md`). Its list shows exactly the providers
whose key is pasted — **Agent Zero API**, **Anthropic**, **Cline**, **Meta**,
**Ollama Cloud**, **OpenRouter**, **Venice** — with a subscription provider
filtered out, since offering a key field for a flow that has none is a dead
end.

## What a provider file says

One key decides which list a provider lands in:

```toml
[providers.github_copilot]
name = "GitHub Copilot"
auth = "github_copilot"                        # ← a sign-in, not a pasted key
description = "Sign in with your GitHub account"
api_key_env = "GITHUB_COPILOT_TOKEN"

[providers.github_copilot.extra_headers]
Editor-Version = "vscode/1.104.3"
Editor-Plugin-Version = "copilot-chat/0.26.7"
Copilot-Integration-Id = "vscode-chat"
User-Agent = "GitHubCopilotChat/0.26.7"
Openai-Intent = "conversation-panel"

[providers.github_copilot.kwargs]
api_base = "https://api.githubcopilot.com"
```

`AuthScheme` (`src/llm/config.rs`) is `api_key` by default and **falls back to
it for an unrecognised value** (`#[serde(other)]`): a provider file written
against a newer build must degrade, not fail the whole parse.

## The two token layers

Conflating them is the classic bug in every third-party Copilot client, so
`src/llm/copilot.rs` keeps them apart by name:

| | what it is | lifetime | where it lives |
| --- | --- | --- | --- |
| **OAuth token** (`ghu_…`) | what the device flow mints | long-lived | `.env`, like any other provider's secret |
| **Copilot bearer** (`tid=…:mac`) | what the API actually takes | ~30 min | memory only, never written |

`copilot::authorize` exchanges the first for the second and caches it in a
process-global map keyed by the OAuth token — a turn's rounds, the `/model`
fetch and every subagent's thread need the same bearer, and re-exchanging per
request would spend a network round trip on each against an endpoint GitHub
rate-limits.

Concurrent cache misses share an exchange gate and recheck the cache after
waiting, so parallel subagents do not all exchange the same OAuth token. A
fresh sign-in's `copilot::forget` does not wait behind that gate — the TUI
loop calls it, and an exchange in flight holds the gate for as long as
GitHub takes to answer: it drops the cached bearer at once and leaves the
token on record, so the exchange that was in flight drops the bearer it
minted instead of caching it under the credential the sign-in replaced.

**The cached lifetime comes from `refresh_in`, not `expires_at`.** A user whose
clock runs ahead gets an `expires_at` already in the past, and keying off it
re-exchanges on *every single request*. `refresh_in` is a duration and immune to
that; a minute of skew comes off it for clock drift and in-flight latency.

### The seam

`auth::request_auth(cfg)` answers *(bearer, base override, headers)* for any
config:

- **`AuthScheme::ApiKey`** → the stored key and no override, with **no I/O at
  all**. Every existing provider's path is byte-identical to what it was.
- **`AuthScheme::GithubCopilot`** → the exchanged bearer and the account's own
  host. A config with no stored token resolves to an empty `RequestAuth` rather
  than calling out: the `/model` picker builds configs for providers that were
  never signed in to, and an exchange attempt there would hang the fetch on a
  request that can only fail.

It lived in this module and returned a `(bearer, base)` pair until the second
subscription arrived: a ChatGPT request needs a **header** carrying the account
it is made on behalf of, which a pair could not express, so the seam moved to
`src/llm/auth.rs` and widened by one field (`docs/providers/chatgpt.md`). Copilot's own
arm is unchanged — its headers list is simply empty.

Both `openai::stream_chat` and `models::fetch_models` go through it. The base
override matters: a Business/Enterprise seat is served from
`api.business.githubcopilot.com`, which the token response names in
`endpoints.api` and the provider file cannot know.

## The request identity

The static half rides `extra_headers` in `providers.toml`. Three headers are
**per-request** and live in `openai::copilot_request_headers`:

- **`X-Initiator`** is *billing-relevant*, not cosmetic: GitHub charges a
  premium request for a user-initiated round and nothing for the agent's own
  tool round trips. The rule is the last message's role — a round the user's
  own text closes is theirs; one closing on a tool result (or on the
  assistant's own text, as a continuation does) is the agent's. Marking every
  round `user` would bill the user several times over for one question. The
  skill call the app makes for a message that opens with `/name` is read past,
  to the message that asked for it (`docs/input/slash-skills.md` *The id says
  who called*): the agent has done nothing yet. A
  **side request** — one the app asks on its own, beside a user message that
  already paid its premium request: the thread title
  (`docs/screen/thread-title.md`), a recap nobody asked for
  (`docs/slash-commands/recap.md`), the message suggested after a turn
  (`docs/input/prompt-suggestion.md`) and auto mode's verdicts
  (`docs/tools/permissions.md`) — is the agent's whatever closes it
  (`OpenAiClient::as_side_request`): its user message is the app's prompt. A
  `/recap` is not one, and nor is a `/compact`: the user typed them.
- **`Copilot-Vision-Request: true`** whenever a round carries an image part,
  without which the API answers `400 missing required Copilot-Vision-Request
  header for vision requests`.
- **`X-Request-Id`** — what GitHub support asks for when a request misbehaves.
  The per-session cache key doubles as one.

The **payload** is trimmed the same way: no `prompt_cache_key`. Copilot's proxy
answers a request shape it doesn't recognise with `model_not_supported` — an
error that blames the *model* — and its caching is server-side, so the affinity
key buys nothing there worth that risk. The same value rides `X-Request-Id`
instead.

`Editor-Version` and `Copilot-Integration-Id` are the two that *fail loudly*
when wrong: missing the first is a `400 missing Editor-Version header for IDE
auth`, and an integration id the server doesn't know is a `400 The requested
model is not supported` — which reads like a model problem and isn't. The
`vscode-chat` id is paired with the VS Code OAuth client id the device flow
uses; the two are checked together server-side.

## Reasoning, vision and the context window

Copilot's `/models` publishes richer metadata than any other provider here, and
`llm::models`' three per-record sniffs gained a branch each — the same
shape-sniffing pattern OpenRouter and Venice already share, so a bare
OpenAI-style list is untouched by all of them.

| | field | note |
| --- | --- | --- |
| context | `capabilities.limits.max_prompt_tokens` | falling back to `max_context_window_tokens` |
| vision | `capabilities.supports.vision` | |
| reasoning | `capabilities.supports.reasoning_effort` | an **array** — the ladder itself |

Three things are worth stating outright:

- **The prompt cap is the window.** Copilot sets the two apart — gpt-4o windows
  128000 tokens but accepts a 63997-token prompt — and the footer gauge and
  auto-compaction exist to keep a turn inside the limit the API *enforces*.
- **`supports` never sends `false`.** An unsupported capability is simply
  absent, so once the object exists, absence is the answer rather than
  "unknown".
- **`reasoning_effort` is the Ctrl+T ladder, straight off the wire.** Every
  other provider gets a hardcoded low/medium/high guess; here the model itself
  names what it takes (`["minimal","low","medium","high"]`,
  `["low","medium","high","max"]`, …), so the cycle offers exactly what the API
  will accept. A model advertising only a thinking *budget* (the Anthropic
  shape) is an on/off reasoner with no ladder.

On the wire the mode is a **top-level `reasoning_effort` string**, not the
`reasoning` object every other provider here takes — and *instead of* it, never
alongside: the object is an unknown field on this endpoint, and Copilot's proxy
answers unknown request shapes with the same misleading `model_not_supported`
400. `Off` is expressed by omitting the parameter, which is what Copilot's
opt-in reasoning does anyway.

### What the list leaves out

`entry_of` skips two kinds of record, because offering either puts a model in
the picker that fails every turn:

- **embeddings / completion** models (`capabilities.type`), which have no chat
  surface at all;
- models served **only** from `/responses` (`supported_endpoints`) — most of the
  current GPT-5 reasoning family — which answer a `/chat/completions` request
  with a 400.

An absent endpoint list means chat completions (the legacy GPT records omit it),
and a record is Copilot's only when its `capabilities` object has Copilot's own
shape — a `type` string, or a `supports` or `limits` object
(`models::copilot_capabilities`) — so every other provider's list passes
through untouched. A gateway's is the case that matters: OmniRoute's records
carry a `capabilities` object of flat booleans beside a `supported_endpoints`
naming the **upstream's** API (`["responses"]` for a Codex model it
discovered), and it serves each of those models over chat completions all the
same. Read as Copilot's, that list took every such model off the picker. The
picker will legitimately show a shorter list than the VS Code model picker
does.

## When it doesn't work

Copilot has more ways to fail than a pasted key does, and most of them look
alike from the outside — so two things exist purely to tell them apart.

**Approval is not access.** GitHub's device flow authenticates the *user*;
whether that user can call Copilot is only settled by the token exchange. An
account with no subscription — or one an org's SSO has not authorised — signs
in perfectly and then fails at the first request. So the worker runs the
exchange **as part of signing in**, while the page that can explain it is still
up, rather than reporting `Signed in ✓` and letting `/model` fail cryptically a
minute later.

**A failure says what to do, and quotes GitHub.** `copilot::exchange_advice`
turns the exchange's answer into a sentence, and the **order** is the design:
a 403 there covers a dozen distinct states, so GitHub's own explanation wins
wherever it sends one, and only where it says nothing do we infer from the
status.

| the answer carries | what the user is told |
| --- | --- |
| `message` starting `API rate limit exceeded` | GitHub's REST rate limit is exhausted — **not** an entitlement problem, though it arrives as a 403 |
| `error_details.notification_id: subscription_ended` | renew at `github.com/settings/copilot` |
| `…: enterprise_managed_user_account` | an EMU account: the administrator must grant a seat |
| `…: go_http_client` / `programmatic_token_generation` | the client was rejected — tokens requested too often, or from a client GitHub doesn't recognise |
| any `error_details.message` (+ `url`) | **GitHub's own words and link**, verbatim |
| `can_signup_for_limited: true` | this account is eligible for Copilot Free but hasn't accepted it — enable it at `github.com/settings/copilot` |
| a 403 naming SAML/SSO | authorize the token for the org at `github.com/settings/tokens` |
| a bare 403 | no usable Copilot entitlement |
| `401` | the OAuth token is dead — run `/login` again |
| `404` | the token was minted by the wrong OAuth app — **not** a subscription problem, and the most misdiagnosed failure in this flow |

The inferred sentences are followed by `(GitHub said: …)` — its own `message`,
or the raw body when the answer isn't JSON, which Copilot's 403s sometimes
aren't (a bare `forbidden`, or `403 Unauthorized: not authorized to use this
Copilot feature`). Dropping the evidence for those would drop it exactly where
the advice is least likely to fit.

**And a success names the seat.** `ExchangedToken::plan_note` reads the `sku` —
`Copilot Free`, `Copilot for Students`, `Copilot Business`, `Copilot
Enterprise` — plus a free seat's remaining `limited_user_quotas.chat`, so the
confirmation reads `Signed in to GitHub Copilot (Copilot Free — 42 chat
requests left this month)`. The plan is the question a sign-in otherwise leaves
open, and a metered seat's allowance is better stated up front than met as a
402 mid-turn. An absent or unrecognised `sku` says nothing — it is optional in
GitHub's own validator, so its absence must not become a confident claim about
the wrong plan.

**Copilot Free works.** It is a *SKU*, not a separate auth path: the same
device flow and the same exchange serve it, and `sku` comes back as
`free_limited_copilot`. What differs is the model set (server-filtered, and in
active churn — the picker discovers it rather than hardcoding) and the meter.

When other models are available, `/model` shows `GitHub Copilot unavailable`
in red with the reason in dim text **beneath the list**. A failed refresh
with usable cached models reads `GitHub Copilot not refreshed` in amber.
`model_error_lines` wraps these messages and caps them at `MODEL_ERROR_MAX_ROWS`
so a long HTML error page cannot push the choices off screen.

## The flow at the boundary

`spawn_copilot_login` (`src/tui/workers.rs`) is the loop's fourth worker and the
only one that runs for **minutes** rather than milliseconds: it polls until the
user approves, the code expires, or its `CancelToken` trips. It reports two
messages on its own `select!` branch — the code, then the verdict — and
`tui::login` handles them:

- a **code** goes on the page and starts the countdown;
- a **success** persists the OAuth token through the same `.env` writer a pasted
  key uses, closes the flow, and toasts `Signed in to GitHub Copilot — run
  /model to use it`;
- a **failure** leaves the page up wearing the reason.

Esc, Ctrl+C and quit all reap the worker. A poll that finds its page gone
delivers nothing — there is nothing to attach the token to, and guessing a
provider would key the wrong one.

The poll's cadence is GitHub's own `interval`, slept in 200 ms naps so an Esc is
honoured about as fast as one mid-turn rather than at the end of a five-second
block. `slow_down` lengthens it (GitHub's new floor if it names one, else the
RFC's five-second penalty); `expired_token` and `access_denied` are terminal.
Both spellings of the expiry are matched — GitHub's own docs contradict
themselves on it, and matching only one turns a routine expiry into "unexpected
response".

Every poll answers **HTTP 200**, error or not: the verdict is in the body's
`error` field, so a status check alone would read a denial as a success. That is
why an unreadable body is terminal rather than "keep waiting" — the latter
loops until the code expires.

## Environment

Nothing new. The Copilot provider is an ordinary `providers.toml` entry, so
`ALTER_ZERO_PROVIDER=github_copilot` selects it, `ALTER_ZERO_MODEL` picks the
model, and `GITHUB_COPILOT_TOKEN` in the real environment outranks the `.env`
store exactly as every other provider's key does — which is also how a machine
that already has a Copilot login (a CI box, a dotfiles export) skips `/login`
entirely.

`ALTER_ZERO_GITHUB_API_BASE` points the two calls this sign-in makes to
GitHub's REST API — the token exchange, and the `/usage` page's quota read
(`copilot_internal/user`, `docs/slash-commands/usage.md`) — at another host:
`https://api.github.com` by default, `smoke.sh` Phase 145's local stub in the
suite. The device flow itself stays on `github.com`.
