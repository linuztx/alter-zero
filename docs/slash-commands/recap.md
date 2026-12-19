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
recap of either kind. Returning to the terminal cancels pending automatic
work. It leaves manual work alone.

Only an eligible conversation arms a timer. The loop sleeps until the
deadline or another event. Only one recap runs at a time. Starting a turn or replacing the
conversation invalidates pending work. An automatic failure gets one
silent retry after 30 seconds while the same conversation remains idle
and unfocused. Manual requests show a blinking `● Recapping…` row and report failures directly.

## What the model receives

Like a thread title, a recap uses a separate request to the current provider
and model. It can consume provider usage. The model has no tools and sees only recent user and assistant text.
The newest eight answered exchanges
and a later unanswered request fit within a 32 KiB prompt budget. Drop
older exchanges whole first. If necessary keep both ends of the newest
messages, splitting only at UTF-8 boundaries. Skip thoughts, tool output,
local notices, attachments and hook notes. Escape message text inside
`<user>`, `<assistant>` and `<pending_request>` tags. A pasted transcript
cannot close a tag and add an apparent turn. Count escaping and tags
against the same budget.

Provider settings cannot attach a previous conversation, replace the
recap instructions or enable tools through the request body. The worker
has 30 seconds for the request.

Validate a single JSON object within 8 KiB, including any short recognized
introduction or surrounding code fence. Reject ambiguous replies, tool
calls and interrupted output. Require a nonempty `summary`. A missing,
empty or null `next_action` leaves out the next step. Collapse each
field to one paragraph so only the renderer can start a separate
`Next:` line. Shorten the summary to 700 characters and the action to 200.
The offline demo supplies a local example through the same interface.
Headless runs never request a recap.

## Verification

`src/app/tests/recap.rs` advances an injected clock across the focus
deadline and retry. `scripts/smoke.sh 200` uses a loopback provider to
check the opt-out, progress row, transcript, error handling and the next
turn's request in a real terminal.
