# Conversation recaps

Run `/recap` while the main conversation is idle to catch up on the task,
progress and outstanding blockers. The prompt stays available while the
recap is being written. A **Recap** cell can include a **Next** line for
an unanswered question, an agreed step or a known way past a blocker.
The cell follows the local notices used by `/goal`. It survives a resize
and appears in the transcript. It adds no input to future turns, changes
no context boundaries and leaves `/copy` pointing at the last reply.

## While you are away

The **Automatic recaps** setting is on by default. Switch it off in `/settings` to
keep only manual requests. A terminal that reports losing focus starts
a 30-minute wait. A turn ending during that wait starts the wait again,
even if it failed or was interrupted. At least three turns must have
completed successfully, including at least two since the last successful
recap of either kind. A focus gain, key press or paste cancels pending
automatic work. It leaves manual work alone. While a subagent's session
is open, the main conversation keeps its deadline without waking the
loop. Closing the session while still away lets an overdue recap run.

Only an eligible conversation arms a timer. The loop sleeps until the
deadline or another event. Only one recap runs at a time. Starting a turn,
forking or replacing the conversation invalidates pending work. A local
notice or background result can arrive without invalidating the request.
A transient automatic failure gets one silent retry after 30 seconds
while the same conversation remains idle and unfocused. Manual requests
show `● Recapping…` with a blinking dot and a blank row before the
composer when space permits. A failure replaces progress with a toast.
Starting a turn with a message, a shell command, `/compact` or a
follow-up cancels the request. A toast names the cause unless the
new turn already has feedback to show. Automatic work ends silently.

## What the model receives

Like a thread title, a recap uses a separate request to the current provider
and model. Set `ALTER_ZERO_RECAP_MODEL` to choose another model on that
provider for recaps alone. These requests can count toward provider
usage. The model has no tools. It sees recent user and assistant text
and which exchanges ended in an interruption. The newest eight exchanges
and a later unanswered request fit within a 32 KiB prompt budget. Drop
older exchanges whole first. If necessary keep both ends of the newest
messages, splitting only at UTF-8 boundaries. Skip thoughts, tool output,
local notices, attachments and hook notes. Escape message text inside
`<user>`, `<assistant>` and `<pending_request>` tags. A pasted transcript
cannot close a tag and add an apparent turn. Count escaping and tags
against the same budget.

An exchange that ended when the user stopped a turn gets an
`<interrupted/>` marker after `</assistant>`, even if the turn produced
only tool calls. Keep the marker when shortening a long reply. Derive it
from the interruption notice and the saved turn summary. A cancelled
`/compact` has no such summary. A later reply to the same request can
finish the exchange. The prompt asks the model to flag relevant
interruptions and wait for evidence before describing work as complete.

A recap on the same model honors an explicit **Off** for thinking. A
different model can have different thinking controls, so it starts with
its own defaults. Both keep the provider's routing, privacy and token
limits, sampling options such as `temperature`, and reasoning controls
such as `thinking`, `think`, `reasoning` and `reasoning_effort`. Only
boolean thinking switches pass through from `chat_template_kwargs`.
Chat Completions keeps OpenRouter’s `transforms` list, including an empty
list to disable transforms, and the `top_a` sampling setting. A transform
must be a string. Plugins such as web search stay off.
Ollama also keeps `options` and `keep_alive`. The Responses API keeps
`text.verbosity` set to `low`, `medium` or `high`, including on a retry
without `text.format`. If the server rejects `text` itself the retry
omits the whole parameter. Explicit Off takes precedence
over conflicting thinking settings. The usual `drop_params` still apply.

The client excludes other body overrides. Provider settings cannot attach
a previous conversation, replace the recap instructions or enable tools
through the request body. Providers that strip a required field such
as the instructions or the Responses storage safeguard cannot run a
recap.

## How an answer is checked

The client sends a JSON schema to the direct OpenAI Chat and Responses
endpoints, ChatGPT Responses, supported direct Messages models and local
Ollama. Other endpoints get the same instructions and validation. An
explicit refusal of the schema before any answer text permits one retry
without it, independent of the transport retry count. Responses servers
can report an unsupported format in an HTTP error's `detail` field or
in a streamed failure.

Manual requests follow the configured retry count for transient failures.
Each request has three minutes, including its retries. A recap overrides
the HTTP timeout on that request so a slow first response can use the full
window. Ordinary turns keep their usual timeout and share the same client.
The delayed automatic retry starts a new request. Errors identify the
failure without copying provider response bodies into the terminal.
For a local server, check its error code before substituting chat
advice. A server such as LM Studio can also report the loaded context
limit in the error message alone. Ignore any separate echoed request.

The stream reader records whether the provider confirmed completion.
Ordinary turns can keep partial text. Recaps require confirmation because
the JSON can be valid even when a later event refuses the reply or the
connection closes early. A Cloud Code recap cannot write tool signatures
to the conversation’s cache, even when the provider sends a tool call
with the same ID as an earlier turn.

| Provider format | Evidence of completion |
| --- | --- |
| Chat Completions | `stop`, `eos`, `eos_token`, `end_turn`, `stop_sequence` or `[DONE]`. A server that ignores streaming can send one whole `message` instead |
| Responses | `response.completed` with no conflicting status or incomplete reason |
| Messages | `message_stop` with no refusal, pause or interruption |
| Ollama | `done: true`, including when the last line also carries text |
| Cloud Code | A successful `STOP` finish reason |

An explicit refusal, filter or token limit takes precedence over later
events, even a successful end marker. A recap reads the provider's
stop reason or structured error code without displaying its explanation.
Manual requests name the problem above the composer. Automatic requests
stop silently on those errors. An interrupted stream without a definitive
reason can still get one retry while the user is away. Chat replies with
several choices are ambiguous and cannot form a single recap. In Chat
Completions, a missing, null or blank `refusal` is a placeholder. Any
other value signals a refusal, even alongside a complete answer.
Check both `delta` and `message`. If a Chat frame has an unfamiliar
field type, read its stop signals separately. An array in `content` or
a non-text error message must never hide a provider filter. A partial
tool call, even one carrying only an ID, also rules out a recap.

Each attempt counts streamed reasoning separately from the answer.
Crossing 128 KiB of reasoning or 8 KiB of answer text cancels that
request and rules out an automatic retry.

Accept one JSON object within 8 KiB. A short introduction and sign-off
can each occupy up to 256 bytes. Formatting such as a backtick-quoted
branch name must close on the same side of the object. A Markdown code
fence can surround the entire object. A caveat about other work, such
as “I can’t confirm the deploy finished”, can accompany the answer.
An explicit withdrawal such as “I can’t confirm that” rules it out.
The parser checks for sample labels and a few direct corrections.
It cannot recognize every retraction in prose or every language.
It accepts extra scalar metadata or one `recap` wrapper and rejects
competing answers, error envelopes, tool calls and
interrupted output. Each reply needs a nonempty `summary`. A missing,
empty or null `next_action` leaves out the next step. Collapse each
field to one paragraph so only the renderer can start a separate
`Next:` line. Shorten the summary to 700 characters and the action to 200.
The offline demo supplies a local example through the same interface.
Headless runs never request a recap.

## Verification

`src/app/tests/recap.rs` advances an injected clock across the focus
deadline and retry. Loopback tests in `src/llm/backend.rs` check successful
and interrupted replies on all five provider formats. `scripts/smoke.sh 200`
checks focus reports, the opt-out, model override, progress spacing at
two widths, transient retry, an early end of stream, cancellation by
message, shell command and `/compact`, and the next turn's request in
a real terminal. Phase 201 pastes a false
pending request into the offline demo, resizes the terminal and checks
the saved recap on `--continue`. It then interrupts a batch of tools
and checks that a fresh recap remembers the interruption after a restart.

The optional `live_anthropic_recap_schema` test sends a synthetic exchange
directly to the Messages API. It disables the prompt-only fallback so a
schema rejection fails the test. Running it requires `ANTHROPIC_API_KEY`
and incurs a charge. The offline suite skips it.
