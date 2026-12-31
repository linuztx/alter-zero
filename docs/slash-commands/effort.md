# `/effort` — the thinking effort slider

> This is the **page** that sets the thinking mode. The mode itself — how a
> model's levels are detected, how one rides the request, how it persists —
> is `docs/llm/reasoning.md`, and Ctrl+T, the one-key cycle over the same state,
> is described there too.

Ctrl+T cycles the thinking mode blind: one press, one step, a toast naming
where it landed. `/effort` shows the whole ladder at once — every level the
active model takes, laid out as a slider — says what the level under the
knob is for, and marks the one the model's provider calls its default. It is
the one way to a ChatGPT model's `ultra`, which Ctrl+T passes by
(`docs/llm/ultra.md`).

```
────────────────────────────────────────────────────────────────────────────────
  Thinking effort
  How much gpt-5.5 thinks before it answers

  faster                                                     deeper
  ●━━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━◉───────────────○
  off            low            medium ✓         high         xhigh
                               default

  High
  Greater reasoning depth for complex problems

  ←/→ to adjust · d for default · Enter to confirm · Esc to cancel
────────────────────────────────────────────────────────────────────────────────
```

**←/→** move the knob one level and stop at the ends (a slider does not
wrap), with **↓/↑** beside them — the slider convention, up and right raise
it, down and left lower it. **Home/End** jump to the lowest and highest
stop, a **digit** to the stop it numbers from the left, and **`d`** back to
the stop tagged `default` from wherever the knob was moved to (a key the
`feat/effort-slider` branch had; the hint names it where the terminal is
wide enough for the whole hint, and drops just that clause where it is not,
so `Esc to cancel` is never what a `…` cuts off). **Enter** or
**Space** confirms: the mode becomes the session's, the page closes, and the
toast Ctrl+T raises confirms it. **Esc** or **Ctrl+C** closes the page with
nothing changed, as does Enter on the level the session already runs.
Nothing is applied while the knob moves — the page is a preview until it is
confirmed, the `/theme` picker's rule — and every other key does nothing,
Ctrl+T included, inert under every picker.

Like every composer-replacing page it works **mid-turn**: it replaces only
the composer, the running turn keeps streaming above it, and a confirmed
level rides the *next* request (Ctrl+T's rule, `docs/llm/reasoning.md`); the
subtitle says so while a turn runs. On a model with no thinking at all the
command answers with Ctrl+T's toast, `{model} does not support thinking`,
and opens nothing. The command lists right behind `/model` and its speed
tiers (`docs/llm/fast-mode.md`): the model, then its two qualifiers.

## What the providers say about a level (findings)

The page needs two things a model's listing may or may not carry: a
**description** of each level, and which level is the **default**. Read off
each shape `llm::models::reasoning_support_of` sniffs:

| provider | levels | description per level | default |
| --- | --- | --- | --- |
| ChatGPT backend | `supported_reasoning_levels: [{effort, description}]` | **yes** — `description`, one per entry | `default_reasoning_level` |
| OpenRouter | `reasoning.supported_efforts` | no | `reasoning.default_effort`, or `off` where `reasoning.default_enabled` is `false` |
| xAI | `capabilities.reasoning_effort` | no | `capabilities.default_reasoning_effort` |
| GitHub Copilot | `capabilities.supports.reasoning_effort` | no | none |
| Anthropic | `capabilities.effort.{level}.supported` | no | none |
| a gateway's flat list (OmniRoute) | `capabilities.effort_tiers` | no | none |
| Venice (and the Agent Zero proxy) | `model_spec.capabilities.reasoningEffortOptions` | no | `defaultReasoningEffort` |
| Antigravity | level-suffixed model ids, grouped | no | for one group: the level `defaultAgentModelId` names |
| Meta | none: the listing names ids alone, so `llm::meta` keeps a table of the levels the API accepts | no | the table's — the level each family's page names, which the API runs with none sent: `high` for Spark, `max` for Ember and Wonder (`docs/providers/meta.md`) |
| Ollama, Cline | a flag or a parameter name | no | none |

OpenRouter's was checked against its live public listing: 476 records, the
`reasoning` object on 356 of them carrying `mandatory`, `default_enabled`,
`supported_efforts`, `default_effort` and `supports_max_tokens` — no text
about a level anywhere, a `default_effort` that is `medium` on about
half of the models that name one and `high`, `xhigh`, `max`, `low` or
`minimal` on the rest, and `default_enabled: false` on 31 (*The default*,
below). The page was then driven in the real binary against
OpenRouter, Anthropic, Antigravity, the Agent Zero Venice proxy and Cline,
whose ladders run from a single mandatory level to off and six. Venice's
public listing was read again afterwards and found to name each model's own
levels and default (`reasoningEffortOptions`, `defaultReasoningEffort`, on
all 101 of its effort-capable models), which the first reading had missed;
the `feat/effort-slider` branch caught it, and also read Antigravity's
`defaultAgentModelId` off its live catalog (`gemini-4-hydrogen-high`), the
one group it names a default for. That field was not checked again here;
a catalog without it, or naming a model outside a group, changes nothing.

So one provider describes its levels, and four name a default.

### Descriptions

A level's description is **the provider's own words when its record gives
them** and a built-in line otherwise (`ThinkingMode::description`: one for
every mode, `off` and `on` included, each short enough to read whole on a
row of a standard terminal). The record's text is kept on the model's
`ReasoningSupport` as `descriptions` — a
`llm::reasoning::LevelDescriptions`, read by `ReasoningSupport::describe`.
A ChatGPT record's `none` entry is the description of `Off`, the mode that
level is, and an entry with no description, or a blank one, describes
nothing.

`LevelDescriptions` keeps one canonical form, so two readings of the same
words are the same value whatever order a record or a file listed them in:
one entry per mode (the first said wins), `off` and `on` ahead of the
ladder, lowest level first. Each text is one plain line. It is a string off
the network shown on a row of a page, so runs of whitespace fold to single
spaces, a control character becomes a space rather than reach the terminal,
and a text past `LEVEL_DESCRIPTION_MAX_CHARS` (200) is cut with a `…`.

The same words close the confirmation toast, Ctrl+T's and the page's alike
(`App::thinking_notice`): `Thinking: high — Greater reasoning depth for
complex problems`, the way a speed tier's toast repeats the backend's cost
statement (`docs/llm/fast-mode.md`). Only the provider's: a key pressed five
times in a row should not read out five sentences of this app's own, so a
level the record left undescribed toasts `Thinking: high`, as before.

One level says more than its record does. A ChatGPT model's `ultra` launches
subagents, so the caption and the toast put `· highest usage` behind its line
(`docs/llm/ultra.md`), and the toast has the built-in line where the record gave
none, since no key lands on that level.

`descriptions` is an `Option`, and its two empty answers differ:
`Some(LevelDescriptions::NONE)` is a record that was read and described
nothing (every provider but one), and `None` is a state restored from a
file written before descriptions were kept — **not known yet**. Every parse
answers the question; a test holds each provider's shape to it. Both forms
on disk keep the difference: `config.json`'s thinking blob and the session's
`model` record (`llm::settings::ThinkingSettings`) and a `/model` cache row
(`llm::model_cache`) write a `descriptions` object, mode label → line,
empty where nothing was said, and leave the key out only while it is
unknown.

### An older file learns them once

A `config.json` from before this page records a thinking state with no
`descriptions` key. Left alone, that model would show the built-in lines
for as long as the entry lived, since a known thinking state was never
probed again. So an unknown `descriptions` is one more reason for the
startup **capability probe** (`docs/llm/reasoning.md` *Where the support state
comes from*; `llm::reasoning::probe_due`): one `/models` fetch on its
worker, the record read out of it, the blob rewritten with the key. Two
rules keep that refresh from costing what the session already had
(`llm::reasoning::after_probe`):

- **The mode the user chose is kept** when the fresh ladder still offers it
  (`ReasoningSupport::mode_or_default`). The probe used to answer with the
  ladder's default outright, which was right only while nothing had been
  chosen — and wrong already for a file that was missing some other fact, a
  speed blob say, and had its chosen mode reset by the probe that fetched
  it.
- **A listing that does not name the model says nothing about it.** An alias
  the provider resolves, a model since delisted: the ladder the session
  holds stands, marked as asked about so the next launch does not ask
  again, and so do the sight, the window and the speed tiers it knew
  (`ModelSession::apply_probe`). Reading "not listed" as "has none of
  these" was survivable while the probe only ran for a model nothing was
  known about; run for one that had a ladder, it would have cost that model
  its Ctrl+T cycle and its context gauge.

A probe that fails leaves everything as it was, and the next launch asks
again.

### The default

`ReasoningSupport::default_mode` — the mode a freshly picked model starts
in, and the stop the page tags `default` — is **the provider's own default
when the record names one the model offers**, then `medium`, then the
ladder's middle, then `On` for a model that takes no level. It preferred
`medium` first until this page: a model whose provider runs it at `high`
when no effort is sent started a step below that, and one that defaults to
`minimal` three steps above. A mode the user has chosen is never moved by
this — the rule decides only where a fresh `/model` pick starts, and where
a mode the ladder no longer offers falls back to. It is never a ChatGPT model's
`ultra`, which starts no conversation (`docs/llm/ultra.md`).

The default can be **`off`**: a model whose provider says it does not think
unless the request asks starts without thinking, which is what the same
request would do with nothing sent. A record says so two ways. The APIs'
own word is a default of `none` — the ChatGPT backend's
`default_reasoning_level`, xAI's `default_reasoning_effort`, OpenRouter's
`default_effort` — read as `ThinkingMode::Off` (`ThinkingMode::parse` takes
`none` wherever it takes `off`). And OpenRouter's `default_enabled: false`,
which it documents as the reasoning state when the client does not set one
and sends on 31 of its 356 reasoning records (`anthropic/claude-opus-4.8`,
`openai/gpt-5.4`, `deepseek/deepseek-v3.2` among them, November 2026):
`default_effort` beside it is then only the level the model reasons at once
asked. Off is a default only where it is a mode the model has — a
reasoner that cannot be turned off keeps the effort its record names, and a
`none` on a ladder without Off is no default. So `default_effort` is a
`ThinkingMode`, not an effort; the files keep its key and labels (`medium`,
and now `off`), and an older build reads `off` as no default at all.

## The page

`App::effort_picker` (`app/effort.rs`) holds one thing: the **mode** the
knob is on — the mode, not a position, so a ladder that changes under the
open page (the probe's answer landing) leaves the knob on the same level
where it is still offered, and on the session's own where it is not. The
stops are derived per draw from `App::thinking` (`App::effort_stops`: each
mode, with whether the knob is on it, whether it is the session's, and
whether it is the default), never stored, so the page cannot disagree with
what the footer and the next request read. A model that turns out not to
think closes the page (`App::set_thinking`).

Confirming hands the loop `Action::SetThinking` — the arm Ctrl+T ends in,
which rebinds the next request, persists and toasts — so the two can never
disagree about what a mode change does.

`ui/effort_view.rs` builds the page line by line; its height is its line
count. The slider's rows all read their columns off one `Track` (the stops,
and the columns from one to the next), so they line up by construction:

- **The header** — the family's (`picker_header`): `Thinking effort` in the
  page title dress over a dim line naming the model. In persistent mode, which
  is not a stop on the track, that line reads `Persistent mode is on — any
  level turns it off`, no stop is marked current, and Enter confirms even the
  level the knob opened on (`docs/llm/persistent-mode.md`).
- **The axis** — `faster` over the track's left end, `deeper` over its
  right, dim: left is a quicker reply, right a more thorough one. Left out
  on a track too short to seat both.
- **The track** — one stop per mode. Everything up to the knob is filled,
  `●` stops joined by `━`, in a gradient from the accent at the track's
  left end to the reasoning purple at its right (`effort_track_color`) — the
  picker family's selection colour running into the one hue that means
  thinking, the footer mode's. The knob is `◉`, bold in the brightest ink;
  what lies past it is dim, `○` stops joined by `─`. The gradient is keyed
  on the **track's** columns, not the fill's, so a cell keeps its colour as
  the knob passes: sliding right reveals more of one gradient rather than
  repainting it. A theme of named colours steps from one end to the other
  at the middle (`lerp_color`).
- **The labels** — each mode's wire label under its stop: the first flush
  with the track's left end, the last with its right, the rest centred. The
  knob's is bold in the track's colour at its stop, the rest dim, and the
  session's current mode wears the family's green `✓`.
- **The `default` tag** — a dim word under the default stop.
- **The caption** — the knob's level spelled out and bold (`Extra high` for
  `xhigh`), with a dim `· current` and `· default` where they apply, over
  its description, word-wrapped.
- **The hint** — or, on a model that takes exactly one level, a line saying
  so in place of keys that would move nothing.

The pitch aims the whole track at `EFFORT_TRACK_COLS` (64) columns whatever
the ladder's length, so a four-level ladder and an eight-level one draw
about the same slider; it is capped at `EFFORT_PITCH_MAX` (20) a step, so a
two-level `off ━━ on` toggle does not stretch across the screen, and never
exceeds what the terminal has between the page's two insets. Sixty-four
because the longest ladder there is — off and seven levels — then stands
nine columns a step, the least that seats `max ✓` beside `ultra`.

On a terminal too narrow for every label, the names that would touch one
already placed are left out (`placed_labels`), and who is placed first is
fixed: the knob's, the two ends, the default, the current, then the rest —
so the knob's own is never the one to go. The current level's `✓` is placed
last of all, and only where the columns after its name are free: a check
never costs a level its name. The caption still says `· current` there.

The description block is as tall as the **tallest** level's at this width,
capped at `EFFORT_DESCRIPTION_MAX_ROWS` (3) with a `…`, shorter ones padded
under: the page is one height wherever the knob is.

The cursor is hidden — a slider has no text to enter — and seated on the
knob (`ui::cursor_visible`; `cursor_position` finds the knob's span, the
`❯`-marker seat's rule with another glyph). The page is still, so its flow
is signed on its rows, and it never has any to flow.

### A short terminal

`effort_view_lines(app, width, height)` builds the first page that fits
(`first_page_that_fits`, `docs/architecture/view-flow.md` *A page that sheds rows before
it flows*):

1. the whole page;
2. without the axis, the `default` tag row and the subtitle, the description
   cut to one row;
3. the track and its labels over one caption row — `High · Greater
   reasoning depth…` — and the hint, between the rules;
4. the same without the rules; then without the labels; then without the
   hint; then the track alone.

The track is on every one, so what the keys move never leaves the screen.

## Testing

The reasoning core (`llm::reasoning`: the descriptions' canonical form, the
built-in lines, the default's order, `mode_or_default`, `probe_due`,
`after_probe`), the record parse (`llm::models`), both persisted forms
(`llm::settings`, `llm::model_cache`), the page's state and keys
(`app/tests/effort.rs`) and its rows at every width and height, in every
theme (`ui/tests/effort_view.rs`) are unit-tested.

`smoke.sh` Phase 176 drives the real binary: the toast on the offline
dummy, which has no thinking, then a stub ChatGPT listing that describes
its levels, started from a `config.json` written before descriptions were
kept. That launch probes once, keeps the chosen mode and writes the
record's descriptions and default back; the page shows the stub's own
sentences, moves with the keys, confirms into the toast, the footer and the
file, and cancels without changing any of them; Ctrl+T ends in the same
toast; and a second launch, the descriptions on file, asks the listing
nothing.
