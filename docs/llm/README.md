# LLM backend

How the app talks to a model, whatever the provider: the real backend and the
`/model` picker, the model-list cache, thinking modes and speed tiers, prompt
caching and usage accounting, waiting out a lost connection, and replies that
answer nothing. Each provider's own sign-in and wire format is in
[providers/](../providers/); the tool loop is in [tools/](../tools/).

| Page | What it covers | Code |
| --- | --- | --- |
| [llm.md](llm.md) | The real backend and the `/model` picker: `providers.toml`, the Chat Completions wire, the key store, retries | `src/llm/backend.rs`, `src/llm/openai.rs`, `src/llm/config.rs`, `src/llm/models.rs`, `src/llm/keystore.rs`, `src/llm/retry.rs`, `src/app/model_picker.rs` |
| [model-cache.md](model-cache.md) | `/model` opens on cached lists; one fetch per provider per session, refreshed behind the rows | `src/llm/model_cache.rs` |
| [reasoning.md](reasoning.md) | Ctrl+T thinking modes: detected per model, sent on the request, persisted with the selection | `src/llm/reasoning.rs` |
| [fast-mode.md](fast-mode.md) | `/fast` and friends: a ChatGPT model's speed tiers as commands | `src/llm/service_tier.rs`, `src/app/commands.rs` |
| [persistent-mode.md](persistent-mode.md) | `/persistent`: a ChatGPT model's turn that keeps going, messages the user and waits without ending | `src/llm/persistent.rs`, `src/llm/persistent_tools.rs`, `src/app/persistent.rs`, `src/app/mode_notes.rs`, `prompts/persistent_mode.md` |
| [ultra.md](ultra.md) | `ultra`, a ChatGPT model's top level: what the request carries for it, and the word to hand work to subagents | `src/llm/ultra.rs`, `src/app/mode_notes.rs`, `prompts/ultra_mode.md` |
| [prompt-caching.md](prompt-caching.md) | Cache breakpoints, cache keys, and the provider's own usage numbers | `src/llm/cache.rs`, `src/llm/wire_history.rs` |
| [offline.md](offline.md) | A lost connection waits and retries instead of failing; a connection lost mid-reply restarts the round | `src/llm/retry.rs`, `src/ui/offline.rs` |
| [unfinished-replies.md](unfinished-replies.md) | A reply that answers nothing (empty, or cut off at the output cap) gets a continuation instead of ending the turn | `src/llm/agent.rs` |
