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

| Model | Maximum output | Thinking levels | Starts at |
| --- | ---: | --- | --- |
| Muse Ember 1.0 and 1.1 | 524,288 | minimal through max | max |
| Muse Spark 1.1 and 1.2 | 131,072 | minimal through xhigh | high |
| Muse Spark 1.3 | 131,072 | minimal through max | high |
| Muse Wonder 1.0 | 131,072 | minimal through max | max |

Spark 1.2 and 1.3 Contributor variants share their version's limits.
Thinking is mandatory. Ctrl+T and `/effort` offer the levels the model
accepts and start where Meta runs with no level sent: the default each
family's page on dev.meta.ai names, which the API also reports for Spark
and Wonder. Ember's answer leaves the level out. The wire sends `reasoning.effort` and requests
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

## When Meta refuses a request

Meta wraps a refusal in `{"error": {"code", "message"}}`. A turn and the
`/model` listing replace that envelope with what to do, through
`meta::key_advice` for a pasted key and `meta::advise` for Meta Muse:

| Meta answers | Shown |
| --- | --- |
| 401, or `invalid_api_key` on any status | pasted key: *Meta refused this API key — check it at https://dev.meta.ai/api-keys or paste another with /login*. Meta Muse drops the minted key and says *send your message again*, which mints another |
| 402, or `billing_not_configured` | no billing on a pasted key's account, or a Muse plan that doesn't cover the request, with `https://dev.meta.ai/billing` |
| 429 | *Meta is rate-limiting this account*, with Meta's words on which limit, then to wait or switch provider |
| anything else with a message | Meta's message alone |

Only the envelope's message fields are read, so nothing else a body
carries reaches the screen. A body with no message passes through as it
came.

## Muse subscription

**Meta Muse** is a separate `meta_muse` account entry. It shares the catalog
and request code with `meta`, so a user can switch between subscriptions and
pasted keys without overwriting either credential. This unofficial flow uses
the public Muse Code client ID from
[Pi's sign-in](https://github.com/earendil-works/pi/blob/ca0d6ac109cf78dd573babf398b11492bbab463d/packages/ai/src/auth/oauth/meta.ts).
The endpoints or access rules may change.

All three login requests identify Alter Zero with its versioned `User-Agent`
and stop at redirects. Without that header `auth.meta.com` can redirect
the request to an unsupported-browser page. Following it turns a refusal
into a successful HTTP response containing HTML. On a redirect or web page
at either device endpoint, the sign-in page names the host to check and
keeps the response body private.

1. The shared device-code worker posts the client ID as a form to
   `https://auth.meta.com/oidc/device/authorization/`. Show the user code and
   the secure prefilled verification link, falling back to the plain link.
   The device code stays private.
2. Wait one interval before posting the device-code grant, client ID and
   device code to `https://auth.meta.com/oidc/device/token/`. Keep waiting
   on `authorization_pending`, respect `slow_down`, and stop on cancellation,
   denial or expiry. This is the same RFC 8628 poll as xAI's
   (`src/llm/device.rs`, `docs/providers/xai.md`).
3. The returned `access_token` identifies the account. Present it as a
   bearer to `POST https://api.meta.ai/muse-code/key` with `{}` and
   `x-api-version: 1.0.0`. Only report success once this returns an
   `api_key`. An account that still needs setup may receive an
   `action_url` instead, which the page shows as the sentence alone with
   the link when it is a secure one. A 401 or 403 here comes moments after
   Meta approved the identity, so the page names the account's Muse
   subscription and the status rather than another sign-in, which would
   end the same way. Any other failure keeps the message fields of Meta's
   refusal, and never the rest of its body.
4. Store the identity under `META_MUSE_IDENTITY_TOKEN`. Cache the Model
   API key in memory for just under a day and use it for listing and
   inference. Mint a new one after expiry or rejection. If a later mint
   returns 401 or 403, repeat `/login`. Meta issues no refresh token.
   `/logout` removes the saved identity and discards its minted key on a
   worker so the page never waits for a mint in progress.

`/usage` reports that Muse subscription limits are unavailable here. The
token counts for individual turns still come from the Responses stream.

The offline integration test in `scripts/smoke/phases/200-meta.sh` points
the device and mint endpoints at a local stub with `ALTER_ZERO_META_ISSUER`.
Changing the models or inference base alone never redirects the identity.

To check device authorization against Meta, leave `ALTER_ZERO_META_ISSUER`
unset and run `cargo test --test live_meta -- --ignored`. The test requests
a code and checks the approval link without printing either. It stops before
approval, needs no account credentials and saves nothing.
