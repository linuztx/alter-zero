# Ctrl+T thinking modes (reasoning effort)

> This is about **what is asked of** the model. What comes *back* — the
> chain-of-thought itself, streamed live and collapsed into a
> `Thought for 1m 5s · 1.5k tokens` cell — is `docs/rendering/thinking-stream.md`.

Reasoning-capable models ("thinking" models) accept a **reasoning effort** —
how much chain-of-thought to spend before answering. This document covers how
the TUI detects that capability per model, the **Ctrl+T** cycle that
switches the mode, where the mode shows (the footer, beside the model name),
how it rides the request, and how it persists.

```
  ❯ ask something…
────────────────────────────────────────────────
  ◆ qwen3-5-35b-a3b medium (venice)        (the footer's model row: {model} {mode} ({provider}))
  ▸ ~/alter-zero ⎇ main
```

Pressing Ctrl+T cycles `off → low → medium → high → off …` (whatever the
model offers), raises a transient `Thinking: high` toast (`docs/screen/toast.md`),
and the next request carries the new effort. On a model with no reasoning at
all, Ctrl+T raises `{model} does not support thinking` instead — the key is
never silently dead. (The cycle sat on Shift+Tab until the terminal-shortcut
work, `docs/input/textarea.md` — Shift+Tab cycles the *permission* mode now,
`docs/tools/permissions.md`.) A reasoning model starts at **its provider's own
default** where the listing names one, and at **medium** (where offered)
where it does not.

**`/effort`** is the same state on a page (`docs/slash-commands/effort.md`): the whole
ladder as a slider, ←/→ to adjust, what each level is for, and the default
marked. Everything below — detection, the wire, persistence — is what both
the key and the page move.

## Detection: what `/v1/models` says

Support is parsed per record by the pure `llm::models::reasoning_support_of`
into [`llm::reasoning::ReasoningSupport`] — `efforts` (the accepted ladder,
canonically ordered), `can_disable`, `default_effort`. Each shape below is
sniffed **per record**, so a custom OpenAI-compatible provider using any of
them works unconfigured:

- **OpenRouter** — a `reasoning` object on the record:
  `{"mandatory": bool, "supported_efforts": ["low", …] | null,
  "default_effort": "medium", "default_enabled": bool}`. A null/absent
  `supported_efforts` means "all accepted" (the default `low/medium/high`
  ladder is offered); an offered `"none"` maps to the Off switch, not a
  ladder rung; `mandatory: true` drops Off (e.g. kimi-k3, whose only mode is
  `max`); `default_enabled: false` makes Off the model's default where Off
  is offered. Records without the object but with
  `"reasoning"`/`"reasoning_effort"` in `supported_parameters` count too.
- **Venice / Agent Zero** — `model_spec.capabilities.supportsReasoning` (+
  `supportsReasoningEffort`). With effort support the model's own
  `reasoningEffortOptions` is the ladder (`"none"` the off switch, not a
  rung) and `defaultReasoningEffort` its default, the default
  `low/medium/high` ladder standing in only where a record lists none — on
  the live catalog (November 2026) all 101 effort-capable models list both,
  64 a ladder other than the trio and 17 without `medium` at all. Without
  effort support the model is an **on/off-only reasoner** (`efforts` empty)
  — it thinks at its own default, and the cycle is just `off ↔ on`.
- **A gateway's flat capabilities** (OmniRoute) —
  `capabilities.effort_tiers` as the ladder, read whether or not a
  `capabilities.thinking` boolean stands beside it: the gateway writes one
  only for a model its capability sources know, and lists the levels
  discovery or its own runtime learning found for the rest. `thinking:
  false` is an answer, and overrules a list the gateway left beside it.
  The gateway counts `"none"` among its tiers, so `Off` is offered only
  where the list names it. A
  list naming no level, or no list at all (the gateway's built-in Codex
  rows), is the gateway saying the level isn't adjustable, so Ctrl+T
  offers nothing there — not even `Off`, which the gateway would pass
  upstream unchecked as the effort `none` (`docs/providers/user-providers.md`).

Copilot, the ChatGPT backend, Anthropic and xAI publish their own ladders,
read as their pages describe (`docs/providers/copilot.md`, `docs/providers/chatgpt.md`,
`docs/providers/claude.md`, `docs/providers/xai.md` — xAI's `capabilities.reasoning_effort`,
whose listed `"none"` is the one way its `Off` is offered).
Meta's listing gives model IDs alone. For known Muse models the version
determines the ladder, starting at minimal and ending at xhigh or max, and
the family its default: high for Spark, max for Ember and Wonder.
They always reason (see `docs/providers/meta.md`).
A model advertising none of these shapes has no thinking: no footer mode, and
Ctrl+T explains.

One of those listings also says what each level is **for**: the ChatGPT
backend's `supported_reasoning_levels` entries are `{effort, description}`.
Those lines are kept beside the ladder (`ReasoningSupport::descriptions`)
for the `/effort` page and the confirmation toast; every other provider's
record describes nothing, and a built-in line stands in (`docs/slash-commands/effort.md`
*What the providers say about a level*).

Two of the levels a ChatGPT record can list are ways of working rather than
depths. `persistent` keeps the model on a task for hours. It is kept beside the
ladder (`ReasoningSupport::can_persist`), never on it, so Ctrl+T does not walk
into it; `/persistent` switches it, and choosing a level leaves it
(`docs/llm/persistent-mode.md`). `ultra` has the model hand work to subagents
unasked. It stays on the ladder for `/effort` to choose, Ctrl+T passes it by, and
it lasts as long as its conversation (`docs/llm/ultra.md`).

## The mode, the cycle, and the wire

[`llm::reasoning::ThinkingMode`] is `Off`, `On`, or `Effort(level)` with the
canonical ladder `minimal → low → medium → high → xhigh → max → ultra`
(`ReasoningEffort`; `ultra` is named only by the ChatGPT backend's newest
models, whose request asks for another level in its place — `docs/llm/ultra.md`
— and, like every rung, is offered only where a model's own record listed it).
`ReasoningSupport::modes()` builds the cycle — `Off`
(when disableable) then the model's efforts, or `[Off, On]` for an
effort-less reasoner — and `next_mode` steps it, wrapping; a stale persisted
mode the model no longer offers steps to `default_mode()`: the
provider-reported default (OpenRouter's `default_effort`, or `off` where its
`default_enabled` is false; the ChatGPT backend's `default_reasoning_level`;
xAI's `default_reasoning_effort`; Venice's `defaultReasoningEffort`; Meta's
table, `high` for Spark and `max` for Ember and Wonder; for one
Antigravity group, the level its catalog's `defaultAgentModelId` names)
where the model offers it — a `none`
default being `off` — else medium, else the ladder's middle, else `On`. It
is also where a freshly picked model starts — at what the same request would
run with nothing sent — and it put medium first, and was never `off`, until
the `/effort` page (`docs/slash-commands/effort.md` *The default*).

On the wire (`openai::build_payload`, applied **after** the provider
`extra_body` merge so the user's choice wins over a file-configured static):

| mode | request | with `reasoning_param = "reasoning_effort"` |
| --- | --- | --- |
| `Effort(e)` | `"reasoning": {"effort": "e"}` | `"reasoning_effort": "e"` |
| `Off` | `"reasoning": {"enabled": false}` | `"reasoning_effort": "none"` |
| `On` | nothing — the model's own default | nothing |

The object is OpenRouter's, and what every shipped chat-completions provider
reads. A server that reads OpenAI's own top-level `reasoning_effort` string
instead — OmniRoute's route to Claude models, which ignores the object — is
named so by its provider block's `reasoning_param`
(`llm::config::ReasoningParam`, `docs/providers/user-providers.md`), and the level then
rides as that string alone, never beside the object.

**The Venice quirk:** live testing showed Venice (through the Agent Zero
proxy) *ignores* `reasoning.enabled` — its hybrid reasoners keep thinking.
The toggle it honours is `venice_parameters.disable_thinking`. So when the
payload carries a `venice_parameters` table (the Venice-family marker — the
built-in `a0_venice` and `venice` providers always have one, for
`include_venice_system_prompt`; `docs/providers/venice.md`), the builder syncs `disable_thinking` to
`mode == Off`, preserving the table's other keys; providers without the table
(OpenRouter) keep a clean payload. `providers.toml` no longer pins
`disable_thinking = true` statically — the mode owns it (previously thinking
was force-disabled for every Agent Zero model).

## Key handling

Ctrl+T arrives as `Char('t')`+`CONTROL` in every terminal — no protocol split
to bridge (Shift+Tab, the old binding, needed both `BackTab` and
`Tab`+`SHIFT` bound; that pair now drives the permission-mode cycle,
`docs/tools/permissions.md`). Cycling works **mid-turn** — like `/model`, it only
rebinds the *next* turn's backend, never the streaming one. While the
`/model` picker, `/login` flow, or Ctrl+R search own the keys, Ctrl+T is
inert; the `/resume` picker keeps its own Tab/BackTab toolbar binding. The
`?` shortcuts band lists `ctrl+t to cycle thinking` (`docs/input/shortcuts.md`).

The pure `App::cycle_thinking` advances `App::thinking`
(`ThinkingState`: the support and the mode, among others) and returns
`Action::SetThinking(mode)`;
the loop rebuilds the backend with the mode in its `ModelConfig`, persists,
and presents the `Thinking: {mode}` toast (presented by the loop so the
boundary's expiry timer arms — `docs/screen/toast.md`). Where the model's record
describes the level, the toast repeats the provider's line after it —
`Thinking: high — Greater reasoning depth for complex problems`
(`App::thinking_notice`). The `/effort` page's Enter returns the same action,
so a mode confirmed there goes through the same arm.

## Where the support state comes from

- **`/model` switch** — the picked `ModelEntry` already carries `reasoning`
  (parsed from the same `/v1/models` fetch that listed it), riding
  `Action::SelectModel` so a successful switch seeds the cycle at the model's
  default mode with no refetch.
- **Startup, saved selection** — `config.json` persists a `thinking` blob
  (`llm::settings::ThinkingSettings`: the mode + efforts + `can_disable` +
  the provider's default and its level descriptions, or the
  `supported: false` marker for a known non-reasoner) beside the saved
  provider/model — the working directory's own entry
  (`docs/config/per-directory-state.md`) — so startup seeds `App::set_thinking`
  straight from the file.
- **Startup, support unknown** — a real backend whose saved settings carry no
  blob (an env-selected model, or the first run since this feature) spawns a
  one-shot background **probe**: `fetch_models` for the active provider on a
  worker thread (a dedicated channel — the `/model` picker's parallel fetches
  can't confuse it), the active model's record read out of the result. The
  probe seeds the state, rebinds the backend so the default mode rides the
  next request, and persists what it learned — but **only onto the recorded
  selection**: an env-overridden model never writes `config.json` (env always
  wins, never sticks), so that combination just re-probes next run. A failed probe leaves
  support unknown silently (background bookkeeping, not a user action). The
  same probe (and the same persisted blob's sibling `vision` field) now also
  reads the model's **image-input** support out of the record — the graceful
  image-attachment gate of `docs/tools/tools.md` "Vision detection" — firing when
  *either* capability is unknown.
- **Startup, a ladder from an older file** — a blob written before level
  descriptions were kept has no `descriptions` key, and is owed the same
  probe once (`llm::reasoning::probe_due`). Its answer replaces the ladder
  and **keeps the mode the user chose** wherever the fresh ladder still
  offers it; a listing that does not name the model at all leaves what the
  session knew of it standing (`llm::reasoning::after_probe`,
  `docs/slash-commands/effort.md` *An older file learns them once*). A ChatGPT
  selection saved before persistent mode is owed it too, to learn whether its
  model has the mode and what it asks for at `ultra`, and so is a `/model` pick
  from a list kept before them (`ReasoningSupport::owes_codex_modes`).
- **Persistent mode going on** — what the model is told in it is in the record
  and in no file, so `/persistent`, or resuming a conversation in the mode, asks
  for it on the same probe unless this session has read it
  (`docs/llm/persistent-mode.md` *What the model is told*).
- **An answer is for the last probe sent or for nobody.** A launch's probe can
  still be out when the session moves to another model. What it then brings is
  dropped, and does not end the wait for the probe the new model may have out:
  each carries the round it was sent in (`ModelSession::settle_probe`).
- **An answer that is no news changes nothing.** It is held against the
  session's record and what the session holds: the record alone would miss what
  a model is told in persistent mode, which no file keeps
  (`ModelSession::apply_probe`).
- **A local server** — asked at every launch and again after every turn,
  known or not, since what it runs is the user's to change
  (`docs/providers/local-models.md` *Facts that move*). A llama.cpp router
  knows a model's levels only once it has loaded it: until then the state is
  `ReasoningSupport::unread`, On and Off with no `descriptions`, which leaves
  the probe due, and it never replaces what was read before
  (`llm::reasoning::stands`, `docs/providers/llama-cpp.md`).

`/clear` never touches the level (the model didn't change), unless it is a
ChatGPT model's `ultra`, which goes with its conversation (`docs/llm/ultra.md`).
A resume brings back what its conversation was left on
(`docs/sessions/session-model.md`). A
switch to a non-reasoning model clears the state (`App::set_thinking(None)`),
which blanks the footer mode.

## Testing

The mode/support/cycle logic, the models-record parse (every provider shape,
the ChatGPT backend's level descriptions among them), the payload mapping
(including the Venice `disable_thinking` sync), the settings round-trip
(including stale-blob degradation and the descriptions' three states), what
a probe's answer makes of a known state, the Ctrl+T grammar (mid-turn,
picker-inert, unsupported-toast), and the footer rendering are all
unit-tested in their modules; the `/effort` page's tests and its smoke
phase are `docs/slash-commands/effort.md`'s. The boundary
wiring (probe, persistence, backend rebinds) is exercised against the real
providers — `tests/live_openrouter.rs`'s ignored live tests plus manual tmux
runs (`docs/llm/llm.md`'s testing notes).

## Known limitations (v1)

- A Venice record with effort support but no `reasoningEffortOptions` gets
  the safe `low/medium/high` ladder; one that lists its options — every
  effort-capable model in Venice's catalog, November 2026 — gets exactly
  those. OpenRouter models use their exact advertised list.
- On a hosted provider the probe covers the model a session starts or resumes
  on. After a pick it runs only for persistent mode and `ultra`, where the row
  is from a list kept before those were read: any other says what its model can
  do. A model switched to via `ALTER_ZERO_MODEL` mid-flight (impossible — env is
  read once) needs no more than that.
- `ThinkingMode::On` sends nothing, so an effort-less reasoner's actual
  thinking depends on the model's own default (Venice's Claude models think
  by default; `off` is the reliable lever there via `disable_thinking`).
