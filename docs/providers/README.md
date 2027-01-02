# Providers

Each provider and how you sign in to it. `/login` asks how you sign in — an
account, an API key, or a local model — and every route ends in the same `.env`
key store. The backend these feed is in [llm/](../llm/).

| Page | What it covers | Code |
| --- | --- | --- |
| [copilot.md](copilot.md) | The `/login` fork (account, API key, local model) and GitHub Copilot's device sign-in | `src/llm/copilot.rs`, `src/llm/auth.rs`, `src/app/login.rs`, `src/ui/login_view.rs`, `src/tui/login.rs` |
| [logout.md](logout.md) | `/logout` removes saved provider credentials | `src/app/login.rs`, `src/ui/login_view.rs`, `src/tui/login.rs`, `src/tui/models.rs`, `src/llm/keystore.rs` |
| [chatgpt.md](chatgpt.md) | ChatGPT Codex: browser PKCE or device-code sign-in, rotating refresh tokens, the Responses wire format | `src/llm/chatgpt.rs`, `src/llm/responses.rs` |
| [claude.md](claude.md) | Anthropic with a Console key or an account sign-in, over the Messages wire | `src/llm/anthropic.rs`, `src/llm/claude.rs` |
| [cline.md](cline.md) | Cline with an API key or a ClinePass sign-in | `src/llm/cline.rs` |
| [antigravity.md](antigravity.md) | Google Antigravity: Google sign-in, project onboarding, the Cloud Code wire | `src/llm/antigravity.rs`, `src/llm/cloud_code.rs` |
| [meta.md](meta.md) | Meta Model API keys, Muse subscription sign-in and model limits | `src/llm/meta.rs`, `src/llm/models.rs`, `src/llm/responses.rs` |
| [xai.md](xai.md) | xAI Grok on SuperGrok: device sign-in, single-use refresh tokens shared across sessions | `src/llm/xai.rs`, `src/llm/keystore.rs` |
| [venice.md](venice.md) | Venice.ai over Chat Completions | `providers.toml`, `src/llm/openai.rs` |
| [ollama.md](ollama.md) | Ollama's native `/api/chat` wire and the `num_ctx` it carries | `src/llm/ollama.rs` |
| [local-models.md](local-models.md) | Signing in to a local model server: the address test, LM Studio, keyless servers | `src/llm/local.rs`, `src/tui/login.rs` |
| [llama-cpp.md](llama-cpp.md) | llama.cpp's `llama-server`: one model or a router, its windows, thinking levels and refusals | `src/llm/llamacpp.rs`, `src/llm/models.rs` |
| [user-providers.md](user-providers.md) | Your own `~/.alter-zero/providers.toml`, laid over the shipped table | `src/llm/config.rs`, `providers.toml` |
| [callback-page.md](callback-page.md) | The browser page every loopback sign-in lands on | `src/llm/loopback.rs`, `src/llm/loopback/page.rs` |
