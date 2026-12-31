# `/fast`, `/ultrafast`, … — speed tiers as commands

> This is about **how fast** a model answers. What it *thinks* before
> answering — the Ctrl+T reasoning effort — is `docs/llm/reasoning.md`, how
> long it goes on working is `docs/llm/persistent-mode.md`, and the sign-ins
> and wire formats the whole thing rides on are `docs/providers/chatgpt.md` and
> `docs/providers/claude.md`.

A **speed tier** is a model's offer to answer faster for more. Two backends
make one, each in its own words:

| | ChatGPT Codex | Anthropic, by API key or Console sign-in |
| --- | --- | --- |
| the offer | codex's *fast mode*, priority processing | the Messages API's *fast mode* |
| what it buys | 1.5–2× the speed | up to 2.5× the output tokens a second; the first token comes no sooner |
| what it costs | more of the plan's usage | twice the standard price, for every token |
| on the request | `service_tier: "priority"` | `speed: "fast"` |
| which models | those whose listing names a tier | those the API serves it on, named in `llm::fast_mode` |

This document covers how the TUI learns which tiers a model offers, the
**per-tier commands** that switch them — one command per tier, `/fast`,
`/ultrafast`, whatever a record says, never a hardcoded row — where the
choice shows (the footer, after the thinking mode), how it rides the
request, what happens when a fast request is refused, and how the choice
persists.

```
  ❯ ask something…
────────────────────────────────────────────────
  ◆ gpt-5.5 medium fast (chatgpt-codex)    (the footer's model row: {model} {mode} {tier} ({provider}))
  ▸ ~/alter-zero ⎇ main
```

Every speed tier the active model offers is a slash command of its own,
named after the tier and listed right after `/model`. ChatGPT's catalog
today lists one tier, `Fast`, and Anthropic's models have the one, so the
palette shows `/fast`; a record listing `Ultrafast` too shows `/ultrafast`
beside it, and a tier the ChatGPT backend adds tomorrow is a command the day
it is listed. Running a tier's command selects it — a transient `Speed: fast
— 1.5x speed, increased usage` toast (`docs/screen/toast.md`) repeating what
the tier costs, and the next request carries the tier; running the same
command again answers `Speed: standard` and the footer word goes away;
another tier's command switches straight over, with no standard step
between. A model that offers no tier at all — an Anthropic model without
fast mode, every other provider's today, and the offline dummy — lists no
tier command: `/fast` typed there matches nothing (`No matching commands`),
and Enter is swallowed like any other miss rather than sent to the model as
a message. The default is **standard** for every model; nothing is billed at
a tier's rate until asked for.

## What codex does (findings)

Read out of `openai/codex` (`codex-rs`), the reference this ports:

- **The wire.** `ResponsesApiRequest.service_tier: Option<String>` —
  `Some("priority")` for fast mode, omitted for standard
  (`codex-api/src/common.rs`; `protocol::config_types::ServiceTier::Fast`
  has `request_value() == "priority"`). Beside it the client sends an
  `x-codex-routing-hint: model={model};tier={tier}` header on every request
  to the ChatGPT backend — `model={model}` alone when no tier is selected
  (`core/src/client.rs`, `build_routing_hint_header`).
- **The gate.** A model supports fast mode when its `/models` record's
  `service_tiers` array carries an entry with `id: "priority"`
  (`{"id": "priority", "name": "Fast", "description": "1.5x speed,
  increased usage"}`), or — the legacy marker — `additional_speed_tiers`
  contains `"fast"` (`protocol/src/openai_models.rs`,
  `ModelPreset::supports_fast_mode`). Some records list a second tier,
  `ultrafast`. `service_tier_for_request` drops a tier the model does not
  list, so an unsupported tier never reaches the wire.
- **The UI.** Each listed tier becomes a slash command named after it —
  `/fast`, `/ultrafast` — inserted right after `/model` and shown only when
  the current model lists it (`tui/src/bottom_pane/slash_commands.rs`).
  Running one toggles that tier (`chatwidget/service_tiers.rs`,
  `toggle_service_tier_from_ui`): on when off, back to the explicit
  `default` when on. The session header paints `fast` in magenta after the
  model name (`history_cell/session.rs`), and `/status` reports the spend by
  speed. A `toggle_fast_mode` keybinding exists with **no default key**.
- **Persistence.** The choice is written to `config.toml` as
  `service_tier = "fast"` (the request spelling `priority` is accepted too)
  and applies to every model that supports it; a model that does not simply
  runs standard, the configured value untouched.
- **Children.** A spawned agent inherits the root's tier only when its own
  model lists it (`agent/child_config.rs`); the Guardian review request
  always sends none.

## What the Messages API does (findings)

From Anthropic's own pages —
[fast mode](https://platform.claude.com/docs/en/build-with-claude/fast-mode),
[rate limits](https://platform.claude.com/docs/en/api/rate-limits),
[errors](https://platform.claude.com/docs/en/api/errors) — and checked
against the live API in December 2026:

- **The wire.** `speed: "fast"` at the top level of a `/v1/messages`
  request; without it the request runs at standard speed. It is the same
  model either way: only the pace its output comes at changes, and the
  answer's `usage.speed` says which it ran at.
- **The models.** Claude Fable 5.2, Mythos 5.2 and Opus 5.5 take it, from the
  Start usage tier up. Opus 5 has it as a **research preview**: the request
  must carry `anthropic-beta: fast-mode-2026-02-01` and the account must have
  been let in. Any other model answers `speed` with a 400 — Opus 5.6 among
  them, which has fast mode on Google Cloud alone, and Opus 4.7 and 4.8,
  which had it and lost it. Opus 4.6, which lost it too, takes the field
  beside that beta and answers at **standard** speed, so a `200` is no proof
  of fast mode: `usage.speed` is.
- **Nothing lists it.** No `/v1/models` record says anything of speed,
  `count_tokens` takes the field and ignores it, and the one endpoint that
  reports an account's fast limits wants an admin key. Which models offer it
  is something to know, not something to ask.
- **Its limits are its own.** A model's fast requests have a rate limit and
  a ramp limit apart from its standard ones. Past either, or with no fast
  capacity left, the answer is a `429` or a `529`. A rate limit's `429`
  carries `retry-after`, short as a rule because the limit refills all the
  time; an account that was never let in has a limit of **0**, which the
  `429` says in its `anthropic-fast-input-tokens-limit` header, with no
  `retry-after` at all. The official SDKs wait a `retry-after` out up to
  twice, and the documented way down is the same request without `speed`.
- **The prompt cache is per speed.** Requests at different speeds share no
  cached prefix (`docs/llm/prompt-caching.md`), so each switch writes the
  conversation into the cache once more, at the new speed's price: cheapest
  at the start of a session, dearest deep into one.
- **Claude Code** has a `/fast` of its own, and settles what the API leaves
  to the client: refused for a limit it goes on at standard speed, greys its
  mark and comes back by itself; refused for good it turns fast mode off;
  turned off mid-turn, the running turn's next request is at standard speed
  already ([its page](https://code.claude.com/docs/en/fast-mode)).

## What we build

One feature over both, on this crate's existing seams — every one of which
the Ctrl+T thinking mode already built, so a speed tier is a second passenger
on each rather than a mechanism of its own:

| | thinking mode (`docs/llm/reasoning.md`) | speed tier |
| --- | --- | --- |
| detected from | the `/models` record's effort ladder | the record's `service_tiers`; on the Messages API, the model's id |
| pure state | `ReasoningSupport` + `ThinkingMode` on `App::thinking` | `SpeedState` on `App::speed` |
| switched by | Ctrl+T (`Action::SetThinking`) | each listed tier's own command (`Action::SetSpeed`) |
| rides the request as | `reasoning: {effort}` | `service_tier: "priority"`, or `speed: "fast"` |
| shown | after the model name | after the thinking mode |
| persisted | `config.json`'s `thinking` blob | `config.json`'s `speed` blob |
| rebinds | the *next* turn's backend | the *next* turn's backend; turned off, the running turn's next request |

### Detection: what a model offers

`llm::models::service_tiers_of` reads one record into `Vec<ServiceTier>` on
the `ModelEntry` — id, name and description, in the record's order — the
same per-record sniff pattern the reasoning, vision and context-window
fields use. The ChatGPT backend's records list theirs. With no
`service_tiers` list the legacy `additional_speed_tiers: ["fast"]` marker
still reads as the fast tier (`ServiceTier::fast()`, no description).

A Messages listing names none, so `llm::fast_mode` names the models that have
fast mode, each with whether its request needs the preview's beta: one tier,
id `fast`, name `Fast`, described `Up to 2.5x speed, 2x the token price` — on
Opus 5 with `, needs access` after it, since most accounts will be refused.
Both read like the palette's own rows and fit an 80-column terminal. An id is
matched whole, so `claude-opus-5` never answers for `claude-opus-5-6`; the API
knows none of these models by a dated id. When Anthropic adds a model, or
drops one, that table is the line to change, and the live test says so
(*Verified live*).

Any other provider's record lists nothing and reads as an **empty** list: a
list is what it lists, so unlike vision there is no "unknown" to carry — a
model with an empty list has no fast mode, full stop.

Which of the two answers is `fast_mode::offered(wire, model, listed)`: on the
Messages wire the table does, whatever the listing, the model cache or
`config.json` said; on every other wire, what was listed. `fetch_models` asks
it for every row, and the session for the model it starts on, resumes or
switches to, whose row may be out of the listing cache
(`docs/llm/model-cache.md`). That is what brings `/fast` to a session whose
model was last seen by a version that knew of no tier for it (`{}`, below),
and what takes it from one whose model has lost fast mode.

The **wire** decides, never the host or the shape of a record. A proxy of the
API's is offered it, though it lists bare ids, and one that doesn't serve it
says so at the first fast request, which turns it off (*When a fast request
is refused*). A gateway that passes the very same records on over another wire
is not: nothing there takes a `speed`.

### The state and the toggle

`llm::service_tier` is the pure core:

- `ServiceTier { id, name, description }` — codex's `ModelServiceTier`,
  verbatim. `is_fast()` is true for the wire id `priority` or a name of
  `fast`; `label()` is the lowercased name (`fast`, `ultrafast`), never the
  bare id, since `priority` says nothing to a user who pressed `/fast`;
  `command_name()` is that label as **one palette token** — codex's own
  rule is `tier.name.to_lowercase()`, and a bare `/token` ends at whitespace
  (`app::command_query`), so a name a catalog could someday carry (`Super
  Fast`) is slugged: anything but letters, digits, `-` and `_` folds to
  `-`, runs collapse, the ends trim (`super-fast`), and a name that leaves
  nothing usable is no command at all.
- `SpeedState { tiers, tier }` — the listed tiers and the selected one's id
  (`None` = standard). `SpeedState::new(tiers, tier)` is `None` for an empty
  list (nothing to select) and drops a `tier` the list does not offer — a
  saved choice the model no longer lists degrades to standard rather than
  riding a request that would be refused, codex's `service_tier_for_request`
  rule. `toggle(id)` is what a tier's command runs — codex's
  `toggle_service_tier_from_ui`: **standard** when `id` is the selection,
  else `id`'s tier, and an `id` the model does not list changes nothing and
  answers the selection as it stands (total rather than panicking; the
  palette only ever offers listed tiers). The new selection is returned for
  the loop to rebind, persist and toast. `paused` beside them says the
  selected tier is being refused for now (*When a fast request is refused*);
  a toggle clears it.

So `/fast` on a standard session is fast, `/fast` again is standard, and
`/ultrafast` on a fast session is ultrafast at once — each command is its
own switch, not a stop on a cycle, which is what keeps the footer honest
about what the next request carries whatever order the commands were run
in.

### The commands

There is no `/fast` in the static registry. `App::commands()` builds the
palette's rows for the session: `COMMANDS` (the built-ins, a `const`) with
one row per tier in `App::speed` spliced in **right after `/model`** — where
codex's `commands_for_input` inserts its `SlashCommandItem::ServiceTier`
entries, a tier being a fact about the model just switched to. Each row is
`SlashCommand::tier(&tier)`: named by `command_name()`, described by the
tier's own cost statement (`1.5x speed, increased usage` — the price of
the speed said where it is bought, which is the half a user cannot see
coming) or, when a record gave none, `Toggle {label} mode`, and carrying
the tier as its effect, `CommandEffect::ServiceTier(tier)` — the one effect
no registry entry carries, since the rows come from the model. A tier
whose name leaves no token, or whose name is a listed command's already,
gets no row: a built-in is never shadowed, `/model` being the door to
everything else. The skills a user may start follow all of these rows
(`docs/input/slash-skills.md`). The rows are built on demand rather than
stored, so they can never disagree with the state the footer and the next
request read; a built-in's clone is a borrowed pointer copy (`SlashCommand`'s
strings are `Cow`s, which is what lets one type serve a `const` table and a
per-session row), so a keystroke's rebuild costs next to nothing.

Everything downstream reads that list: `matching_commands(&commands, query)`
is the filter the palette, ↑/↓ and Enter share, and the palette band renders
a tier row exactly as it renders a built-in (`ui::command_menu_lines`), the
`(n/total)` counter under the rows counting it like any other.
Running one is `App::toggle_speed_tier`: the pure state toggles at once and
the loop is handed `Action::SetSpeed(Option<ServiceTier>)`. It works
**mid-turn**. Turned **on**, it is Ctrl+T's rule: the pure state moves now
and the *next* turn's backend is rebound, the running turn streaming on its
own thread, untouched. Turned **off**, it reaches that running turn too, from
its next request on, and its subagents' and a summary's: a turn can go on for
an hour, and each request of it is billed at the tier's rate. The lane they
share carries it (*When a fast request is refused*).

The loop's `Session::set_speed` does the four things Ctrl+T's `set_thinking`
does: `ModelSession::rebind_speed` rebuilds the backend with the tier in its
`ModelConfig`, `persist` writes the choice beside the model selection, the
rollout records it (`docs/sessions/session-model.md`), and the toast is
presented from the loop (so the boundary's expiry timer arms —
`docs/screen/toast.md`). The toast repeats the tier's description —
`Speed: fast — 1.5x speed, increased usage` — because the price of the speed
is worth saying where it is bought; a tier described with nothing reads
`Speed: fast`, and standard reads `Speed: standard`.

### The wire

`ModelConfig::service_tier` (from `Selection::service_tier`) carries the
selected tier's id, and each wire spells it its own way:

| wire | request |
| --- | --- |
| Responses (`docs/providers/chatgpt.md`) | `"service_tier": "priority"` beside `reasoning`, `store`, `prompt_cache_key` |
| Chat Completions | `"service_tier": "priority"` beside `prompt_cache_key`, before the provider `extra_body` merge |
| Messages (`docs/providers/claude.md`) | `"speed": "fast"` beside `thinking`, before the provider `extra_body` merge |
| standard, on any of them | no field at all — the backend's own default, never a `"default"` or a `"standard"` it would have to know |

The Chat Completions wire takes the field because OpenAI's own API does;
since a tier is only ever set to one the model's *record* listed, and only
the ChatGPT backend's records list any, no other provider ever sees it. The
Ollama and Cloud Code wires ignore the config field entirely.

`fast_mode::speed(cfg)` decides the Messages field: the wire, the model and
the tier must all say so, so a tier that reached a config any other way sends
nothing rather than a 400. It is never that API's own `service_tier`: that one
is its Priority Tier, capacity bought ahead, which fast mode can't be combined
with.

A model in the preview also gets the `anthropic-beta` it asks for, on a header
line of its own beside the sign-in's `oauth-2025-04-20` and any a user's
`extra_headers` name: the API reads every line (checked live), so nothing has
to be merged. The other models are sent no beta, as the API's pages have it.

On the ChatGPT backend the request also carries codex's routing hint:
`chatgpt::routing_hint(model, tier)` renders `model={model}` on every
request and `;tier={tier}` when a tier is selected, attached by
`openai::chatgpt_request_headers` beside the `session_id`/`conversation_id`
cache-affinity headers and gated the same way — a pasted-key provider never
sees a codex header.

These requests deliberately run at **standard** whatever the session's tier:

- a subagent whose definition **pins another model** (`OpenAiClient::with_model`
  drops the tier with the thinking mode and the vision verdict — all three
  were detected for the model being replaced, and a tier the pinned model
  does not offer is a request the backend may refuse; codex's
  `apply_spawn_agent_service_tier` makes the same cut). An inheriting
  subagent runs on the session's config and so at the session's speed.
- the **auto-mode classifier** (`SafetyClassifier::new` clears it beside
  the thinking mode): a verdict is a few tokens, priority processing bills
  plan usage, and `ALTER_ZERO_CLASSIFIER_MODEL` may name a model that lists
  no tier at all. Codex's Guardian request sends none for the same reason.
- the **thread title** (`docs/screen/thread-title.md`), a **recap**
  (`docs/slash-commands/recap.md`) and a **prompt suggestion**
  (`docs/input/prompt-suggestion.md`), asked with the classifier's config:
  nobody is timing any of these answers.
- nothing else: the `/compact` summary rides the tier like any other turn
  of the same model.

### When a fast request is refused

Fast mode on the Messages API can be refused while the model itself is fine,
and a turn must not fail over its speed. `OpenAiClient::stream_chat` answers
a refused fast request itself, before the retry driver sees it, by sending
the round again from the shallow copy of its messages it kept — what a
refused native tool search does (`docs/tools/tool-search.md` *When a wire
refuses*), whose own loop runs inside this one, so each steps a request down
on its own account and neither undoes the other:

| the API answers | what happens |
| --- | --- |
| `429` with a `retry-after` of ten seconds or less | the request waits it out and goes again at fast speed, twice at most, as the official SDKs do |
| any other `429`, or a `529` | the request goes again at once at standard speed, and fast mode is **paused**: for as long as `retry-after` says, a minute at least and a day at most |
| a `429` whose fast limit is 0, in its headers or, where a proxy dropped them, in its words; or a `400` or `403` about fast mode itself | the request goes again at standard speed, and fast mode is **off**: the account has no access to it on this model |
| a `400` or `422` that blames `speed` | the same: whoever answers doesn't serve it on this model |
| a `429` for a spent budget (`enforced_spend_limit_reached`) | passed on as it is, since no speed would get past it |

A refusal comes before the first byte of an answer, so nothing streamed is
ever withdrawn. What fails at standard speed takes the ordinary path.

A short wait is worth it because falling back is not free: the other speed's
cache is cold, and the whole conversation would be written into it. The
**minute** has the same two reasons behind it. The limit is counted per
minute and refills all the time, so after one it is as full as it gets; and
it is well inside the five minutes the cache keeps a prefix, so the fast
copy of the conversation is still there to come back to.

Blaming `speed` means naming the field: in backticks, as the error's own
`param`, or as the path a bad value sits at (`speed: Input should be…`),
which a gateway may repeat inside words of its own. The bare word, or a
longer path that ends in it, could be a tool's own parameter. The API does
not say how it words a refusal to an account that may not use fast mode, so
any refusal that names *fast mode* is read as that.

Both states live in one **lane** (`fast_mode::Lane`), shared by every client
the session builds for the model — the turn's, its subagents', a
`/compact`'s, the next rebuild's — so one refusal answers for all of them. A
client reads it before each request, and sends no tier while it is paused or
closed. A `/model` switch or a resume starts a new one, since a limit belongs
to its model.

The lane also keeps what the user has yet to be told, which the loop takes at
its bottom (`Session::sync_speed_lane`):

- **Paused**: a dim toast, `Fast mode paused for 1m: rate limit reached`, or
  `…: the API is overloaded`, and the footer's tier word goes dim and reads
  `fast paused` until the pause is over. Then it is fast again, with nothing
  to press. `/fast` during a pause turns fast mode off, as it always does
  while it is selected.
- **Off**: a red toast, `Fast mode off: no access to it for claude-opus-5 on
  this account`, or `…: claude-opus-5-5 doesn't take it here`, and the
  selection itself goes to standard: the footer word leaves, `config.json`
  and the rollout record it, and the next launch doesn't ask to be refused
  again. `/fast` opens the lane and tries once more.

A ChatGPT request is never refused this way — the backend serves a tier or
answers for the whole account — so its lane only ever closes at the user's
word.

### Where the state comes from

- **`/model` switch** — the picked `ModelEntry` carries its
  `service_tiers`, riding `Action::SelectModel` so a successful switch seeds
  the tier commands with no refetch. The **current selection carries across**
  when the new model offers the same tier (codex keeps its configured tier for
  any model that supports it) and falls back to standard otherwise. Fast mode
  carries between Anthropic's fast models, and between the key and the
  Console sign-in; between ChatGPT's `priority` and Anthropic's `fast`, two
  tiers with two prices, it doesn't.
- **Startup, saved selection** — `config.json` persists a `speed` blob
  (`llm::settings::SpeedSettings`: the listed tiers and the selected id)
  beside the `thinking` blob, in the working directory's own entry
  (`docs/config/per-directory-state.md`), so startup seeds `App::set_speed` from
  the file and the tier rides the first request. The **empty** blob (`{}`)
  is the marker for a model known to list no tier — the
  `ThinkingSettings::unsupported` idea — so startup never re-probes for it.
- **On the Messages wire the tiers are always known**
  (`SpeedSettings::resolved`): whatever the blob says it lists, the table is
  what the model offers, and only the selected tier is read from it. So the
  `{}` every Anthropic selection was saved with before fast mode came to them
  hides nothing, and startup has no question to ask.
- **Startup, support unknown** — elsewhere, a file from before this feature
  has no blob at all, and the existing capability probe
  (`docs/llm/reasoning.md`) fires for that as it does for an unknown thinking
  or vision state: one background `/models` fetch, the active model's record
  read out of it, the tiers adopted and persisted. A selected tier the record
  no longer lists is dropped and the backend rebound so the next request stops
  carrying it. As everywhere, an env-overridden selection never writes back.
- **Until the probe answers, the tiers are a third state — unknown — and
  `persist` treats it as one.** `ModelSession::speed_known` says whether the
  tiers were ever learned first-hand (the saved blob, a switch, the probe),
  and `SpeedSettings::recorded(known, state)` writes **no blob at all**
  while they were not: a Ctrl+T that persists in the seconds before the
  probe answers, or after a probe that failed, would otherwise write the
  empty blob — the marker for a model *known* to list none — and the next
  launch would read it as a reason never to probe again, leaving `/fast`
  dead for that model in that directory with nothing ever saying why. The
  review of a parallel implementation demonstrated exactly that sequence
  against this code, which is why the rule has a pure test of its own.
- **A resume** — the conversation comes back on the model *and* the tier it
  was left on, whatever the directory's entry says by then: every switch is a
  `model` line of its rollout (`docs/sessions/session-model.md`), read as what
  the model offers now, as the startup blob is. A conversation recorded before
  fast mode came to its model gets the command with it.

`/clear` never touches the state (the model did not change); a switch to a
model listing no tier clears it (`App::set_speed(None)`), which blanks the
footer's tier word and takes the tier rows out of the palette.

## Verified live

### The Messages API

On 2026-12-31, with an API key (`tests/live_caching.rs`,
`live_anthropic_api_key_answers_at_fast_speed`, and the real binary in tmux
through a logging relay):

- The body the app writes for `claude-opus-5-5` with fast mode on is run at
  it: the answer's own `usage.speed` says `fast`, and `standard` with it off.
- An 800-word story, one sample at each speed: 254 output tokens a second
  against 84, the first of them no sooner.
- `/fast` was offered on a selection saved by a version that knew of no tier
  for the model, on the palette and in its toast with what it costs, and the
  next request carried `speed: "fast"`; off again, it carried nothing.
- The live test asks **every** model the account lists, offered or not, and
  goes by `usage.speed`: `claude-opus-5-5` and `claude-fable-5-2` ran at fast
  speed, `claude-opus-4-6` took the field beside the beta and ran at standard,
  and the other thirteen refused it. So it fails on a model that gains fast
  mode or loses it. `claude-mythos-5-2` is in the documentation and not on
  this account's list.
- `claude-opus-5` on an account outside its preview answers a fast request
  with a `429` whose `anthropic-fast-input-tokens-limit` is `0`, no
  `retry-after` beside it: the turn was answered at standard speed, the toast
  said why, and the saved selection went back to standard.
- What the API says of a field it won't take: `` 'claude-opus-5-6' does not
  support the `speed` parameter ``; for a preview model with no beta, `` To
  use the `speed` parameter with 'claude-opus-5', send the … header ``; and
  for a bad value, `speed: Input should be 'fast' or 'standard'`.

The Console sign-in was not run live on this code, its refresh token being no
longer valid. Its request differs only in what it authenticates with, a bearer
and its own `anthropic-beta` line, which the header test holds beside the
preview's. A parallel implementation that sends the same request did run on
one that day, and reports what the key showed here: `claude-opus-5-5` and
`claude-fable-5-2` at fast speed. `live_anthropic_console_answers_at_fast_speed`
is the test to run with a valid token.

### ChatGPT

Run against a signed-in ChatGPT account (`tests/live_caching.rs`,
`live_chatgpt_fast_mode_is_listed_and_a_priority_request_is_served`, the
ignored live test): every one of the account's seven models —
`codex-auto-review`, `gpt-5.5`, `gpt-5.6-luna`, `gpt-5.6-sol`,
`gpt-5.6-terra`, `gpt-6-astra`, `gpt-reserve` — listed exactly one tier,
`Fast=priority`, described `1.5x speed, increased usage` (`2x` on
`gpt-6-astra`); no record listed `ultrafast` on that account. The same
one-word prompt answered both at standard and with `service_tier:
"priority"` + the routing hint, each with a usage frame (`input: 20,
output: 5`). One sample says nothing about speed and is not measured; what
it proves is that the field and the header are accepted and served.

Re-run on 2026-09-17, after the provider's rename (`docs/providers/chatgpt.md`) and
with the per-tier commands in place, under `CHATGPT_CODEX_REFRESH_TOKEN`:
the same seven models, each listing exactly one tier — `Fast=priority`,
`1.5x speed, increased usage` (`2x` on `gpt-6-astra`) — and the standard
and the priority request each answered with a usage frame. The real binary,
driven in tmux against the account with `ALTER_ZERO_MODEL=gpt-5.5`, listed
`/fast` right after `/model` wearing `1.5x speed, increased usage`, toasted
`Speed: fast — 1.5x speed, increased usage` with `gpt-5.5 medium fast` in
the footer on the first run and `Speed: standard` on the second, and wrote
the rotated refresh token back under the new variable. No live record lists
a second tier yet, which is why the second row is exercised by `smoke.sh`
Phase 117's stub-served two-tier catalog rather than live.

## Testing

The tier parse (a listed catalog, the legacy marker, a nameless or id-less
entry, a record listing none), the state and its toggle (select, the same
command back to standard, a straight switch between two tiers, an unlisted
id changing nothing, the stale-choice fallback), the command name (codex's
lowercased name, the slug for a name that is not one token, a name that
leaves none), the two payloads and the routing hint, the pinned-model and
classifier drops, the settings round-trip (the blob, the empty marker, a
legacy file, the three-state `recorded` rule), the palette (no `/fast` in
the registry, one row per listed tier right after `/model` with the
record's description, the generic description for a tier described with
nothing, no row for an unusable or shadowing name, the rows gone with the
state), the key path (`/ultrafast` Enter →
`SetSpeed`, the same command back to standard, `/fast` then `/ultrafast`
switching straight over, mid-turn, an unmatched `/fast` swallowed rather
than sent), the band's rendering of a tier row, and the footer wearing any
tier's name are unit-tested in their modules. The boundary wiring — probe,
persistence, backend rebinds — is exercised by the live test and by running
the app; `smoke.sh` Phase 117 drives both sides in the real binary: the
dummy showing no tier row (`No matching commands`, Enter swallowed, no
footer word, no `Speed:` toast), then a ChatGPT Codex model whose listing
— served by a local stub standing in for the token mint and the `/models`
catalog — names two tiers, `/fast` and `/ultrafast` rows after `/model`
wearing the record's descriptions, each toggled with its toast and its
footer word, one listing fetch on the stub's log, then a turn on a tier, a
switch after it, and `--continue` coming back on the newest. Phase 1 asserts the
palette's row cap by counting rows rather than naming whichever command
sits eighth, so the tier rows landing before `/login` break nothing.

The Messages half is `llm::fast_mode`'s own: which models have a tier and
which need the beta, what each failure is read as, how long a pause lasts, and
the lane through its states. `llm::models` fetches one listing over two wires,
and only the Messages one offers the tier. `llm::openai::speed_tests` drives
the client against a stand-in for the API and checks the speed each request
goes out at: a refusal answered in the same call, a short wait kept to and Esc
out of it, a spent budget passed on, a refused tool search and a refused speed
in either order. `llm::backend` holds the turn, its agents and a rebuild to
one lane. `smoke.sh` Phase 222 runs the app against a stub of the API that
logs the speed of every request: `/fast` offered over an older version's saved
selection, a pause and the way out of it, off in the middle of a turn, off for
good, each switch in the rollout, an older conversation resumed, `/model` to a
model without fast mode and back to one with it out of a list an older version
kept, and a headless run.

## Known limitations (v1)

- A record's `default_service_tier` is not honoured (every record ships
  `null` today, and codex treats a configured choice as outranking it
  anyway); the default here is always standard.
- The tier is per selection, not global: switching to a model that lists it
  carries the choice over, but a fresh directory starts from the last
  selection made anywhere, exactly as the thinking mode does.
- Nothing measures the speed. The toast repeats the backend's own claim and
  the plan usage it costs; whether a given request was faster is the
  backend's business. The Messages API's `usage.speed` goes unread for the
  same reason: a request one of the table's models takes runs at the speed it
  asked for.
- The Messages models are a table in the code, since no listing says which
  have fast mode: one that gains it is offered `/fast` from the version that
  adds its row. The live test fails until then.
- Opus 5.6 is not in the table. The API answers its `speed` with a 400; only
  Google Cloud serves it fast, which no provider here reaches.
