# Native web search and page retrieval

The two small tools share one Rust backend in `src/llm/web/`. They are ordinary
tools in the lead and eligible subagent tool sets, available independently of
the model provider, configured MCP servers and skills. The companion
`$web-search` skill teaches source selection, verification and citation.
No search loads a page automatically. No fetch asks another model to answer
a question.

## What leaves the machine

The default recipient for both operations is Keenable alone. A user can
select an ordered list for each tool in `{config_home}/tools.toml`. An
approval covers **one operation, its query or URL list, and the complete
ordered list of possible recipients**. The prompt shows all of them before
the first request. A remembered rule belongs to that operation and provider
order in that project. Adding or reordering providers requires a new decision.
The existing permission modes, hooks and headless refusal still apply.

The executor and the gate use the same immutable configuration and the same
arguments after any hook rewrite. A disabled tool, a bad configuration or
invalid input cannot send a request, even when a hook approved the call.
The agent checks availability, limits and provider keys before running
hooks. A fork can see the lead's tool definitions for prompt caching, but a
web tool outside its allowlist cannot trigger a hook or a permission prompt.
No retry goes through a shell or a registered MCP server. Independently
configured shell commands and MCP servers have their own permissions.

Accept public HTTP and HTTPS URLs only. Reject embedded credentials, local
names and non-public address literals before sending the batch. A hosted
reader resolves names and follows page redirects remotely. Local checks
cannot attest to the addresses that reader eventually visits. Treat titles,
snippets, pages and provider messages as untrusted tool data. A page cannot
authorize another action.

## Configuration

The binary embeds the repository's `tools.toml`. A user file overlays only
the fields it supplies. The working directory and its `.alter-zero/` are
never searched. An unreadable or malformed override closes access and
reports the problem. Provider lists replace the whole list for that tool.
The endpoints are fixed. Keys come only from the corresponding provider's
own variable. A generic model key is never used here.

| Tool | Required | Optional | Default |
| --- | --- | --- | --- |
| `websearch` | `query` | `max_results` | 5 results |
| `webfetch` | `urls` | `max_chars` | 20,000 characters of content across up to 10 URLs |

The default deadline is 30 seconds for the whole call. Both switches start
on and follow the master **Tools** switch. The per-directory preferences
and one-run environment overrides follow `docs/config/settings.md`.

A minimal override in `~/.alter-zero/tools.toml` can change searches alone.
Here Exa can receive a query if Keenable is temporarily unavailable. Fetch
requests still go only to Keenable.

```toml
[websearch]
providers = ["keenable", "exa"]
max_results = 8
```

`ALTER_ZERO_CONFIG_DIR` moves this file with the rest of the configuration.
Restart after editing. The override is a regular file of at most 64 KiB.
Limits are positive integers. The result and character settings are defaults
that a call may override within the hard caps of 50 results and 100,000
characters. `webfetch.max_urls` applies before deduplication and cannot
exceed 10. Each `timeout_seconds` can be at most 300. The two one-run switches
are `ALTER_ZERO_WEBSEARCH` and `ALTER_ZERO_WEBFETCH`.

## Providers

| Name | Endpoint | Optional variable | Protocol detail |
| --- | --- | --- | --- |
| `keenable` | `https://api.keenable.ai/mcp` | `KEENABLE_API_KEY` | Named with `X-Keenable-Title`. Uses `X-API-Key` when supplied. |
| `exa` | `https://mcp.exa.ai/mcp` | `EXA_API_KEY` | Bearer token when supplied. Check the rate-limit flag in result metadata. |
| `parallel` | `https://search.parallel.ai/mcp` | `PARALLEL_API_KEY` | Bearer token when supplied. Excerpts are labelled. |
| `tavily` | `https://mcp.tavily.com/mcp/` | `TAVILY_API_KEY` | Bearer token when supplied. Keyless calls send `X-Tavily-Access-Mode: keyless`. |
| `jina` | `https://r.jina.ai/` | `JINA_API_KEY` | Fetch only, one URL per GET. Bearer token when supplied. |

These keys use the environment and the personal key store. Each goes to
one endpoint only. Provider messages can carry payment or signup offers and
can echo input. Return a short local error instead. A successful HTTP status
can still carry an MCP error, a quota document or an authentication failure.
Parsing those before reading the results prevents a service failure from
looking like an empty search.

## Execution and replay

Use the agent's existing tool thread. Build a stateless MCP `tools/call`
on demand for Keenable, Exa, Parallel or Tavily. Jina Reader can read
pages directly. Searching through Jina would send queries on to a separate
search engine, outside the chosen recipient list. The separate Jina skill
still covers PDFs and screenshots. No registration, initialization request,
startup connection or idle web worker is needed.

Keenable and Parallel receive distinct opaque identifiers derived from the
recorder's conversation identity. Search and fetch share each provider's
identifier across turns and resume. This is independent of MCP transport
sessions. Only an explicitly configured next provider may handle temporary
failures or rate limits. Never retry a success, an empty search, invalid
input, a refusal, a cancellation or an expired deadline. Never resend
successfully read pages. Bound network reads separately from the character
budget. Preserve URL order, mark excerpts and truncation, and report
individual page failures.

Each response is limited to 4 MiB, including SSE comments and intermediate
events. The tool thread creates a current-thread runtime and a connection
pool when first needed. Its HTTP client uses the existing trust roots and
MCP client identity, refuses redirects, and leaves retries to the provider
loop. Cancellation drops the request future and driver. A cancellation cannot
recall a request a provider already received.

Searches keep the provider's ranking and up to 1,024 characters of text per
result. A fetch returns each distinct URL once in first-requested order,
with a single shared character budget. Shorter pages release unused budget
to longer ones. Successful pages stay in the response when another fails.
An explicit page error is final. A transient service failure can pass only
unresolved pages to the next provider.

The existing tool record carries the summary and bounded source text through
the transcript and model replay. This keeps the collapsed cell short and the
expanded view useful. Tests use recorded shapes, fake transports and the
offline demo. Live provider calls are outside the routine suite.
