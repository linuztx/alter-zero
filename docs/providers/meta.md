# Meta Muse

Select **Meta** under **Sign in with an API key** in `/login`. The
`meta` provider uses `META_API_KEY` as a bearer for model listing and
inference through Meta's Responses API at `https://api.meta.ai/v1`. See
[Pi's Meta provider](https://github.com/earendil-works/pi/blob/ca0d6ac109cf78dd573babf398b11492bbab463d/packages/ai/src/providers/meta.ts).

## Models and limits

`GET /v1/models` lists the models this credential can access. Both the list
and individual model records currently give IDs without limits. Use the
[Pi catalog](https://github.com/earendil-works/pi/blob/ca0d6ac109cf78dd573babf398b11492bbab463d/packages/ai/catalog/providers/meta.ts)
(pi-ai 1.10.0, sourced from models.dev) for missing capabilities on known
chat models. Never add models the account didn't list. Image generation,
video, voice and segmentation models cannot run a coding conversation.

All the models below accept text and images, support tools, and have a
1,048,576-token context window. The output limit includes reasoning. The
context gauge and auto-compaction use the full window. The Responses request
sets `max_output_tokens`, which a user can lower in the provider's `kwargs`.

| Model | Maximum output | Thinking levels |
| --- | ---: | --- |
| Muse Ember 1.0 and 1.1 | 524,288 | minimal through max |
| Muse Spark 1.1 and 1.2 | 131,072 | minimal through xhigh |
| Muse Spark 1.3 | 131,072 | minimal through max |
| Muse Wonder 1.0 | 131,072 | minimal through max |

Spark 1.2 and 1.3 Contributor variants share their version's limits.
Thinking is mandatory. Ctrl+T and `/effort` start at medium and offer the
levels the model accepts. The wire sends `reasoning.effort` and requests
automatic summaries. As on the other Responses routes, the client replays
conversation and tool items and leaves opaque reasoning out of history.
Meta accepts `tool_choice: "auto"` and rejects a forced function choice. The
ordinary Responses call and result items carry the same `call_id` through
a tool round.

## Prompt caching

The shared Responses wire sends `store: false` and the session's
`prompt_cache_key`. Keep the prefix stable across tool rounds. Meta decides
which tokens to reuse. The completion event reports `input_tokens_details.cached_tokens`
and `output_tokens_details.reasoning_tokens` alongside total input and output
(see `docs/llm/prompt-caching.md`). Cache hits vary by request.
