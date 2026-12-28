# MCP elicitation — a server asks the user

In the middle of its work a server may need something only the user can give: a
yes before it deploys, a name for the report, a sign-in on its own website. The
protocol's word for it is **elicitation**. The call that made the server ask
waits, the question takes the composer's place, and the answer goes back to the
server.

```
❯ Ship 2.4.1

────────────────────────────────────────────────────────────
 MCP server "docs" asks for your approval · approve_deploy

 Deploy 2.4.1 to production?

 ❯ 1. Accept
   2. Decline

 Enter to select · ↑/↓ to navigate · Esc to cancel
────────────────────────────────────────────────────────────
```

```
❯ Ship 2.4.1

  Called Docs (ctrl+o to expand)
  ⎿  User accepted “Deploy 2.4.1 to production?”

● 2.4.1 is out.
```

It is a third modal beside the permission prompt and the `AskUserQuestion`
form (`docs/tools/permissions.md`, `docs/tools/ask.md`), and it is not a
variant of either: the permission prompt is this app asking about the agent,
the form is the agent asking, and here a program neither of them wrote does.
So its title says who, first.

## What a server can ask

`mcp::parse_elicitation` reads the request into one of two things
(`src/mcp/elicitation.rs`).

**A form**, whose schema the protocol keeps flat: named fields, each a text, a
number or a pick.

| the field's schema | on screen |
| --- | --- |
| no fields at all | a yes or a no: `Accept`, `Decline` |
| `string` | a line to type; several with Shift+Enter, unless it has a `format` |
| `string` with a `format` of `email`, `uri`, `date`, `date-time` | the same on one line, with an example in the empty field and a check |
| `number`, `integer` | a line, `a whole number from 1 to 10` in the empty field |
| `boolean` | `Yes`, `No` |
| `enum`, or `oneOf` with `const` and `title` | the options, numbered |
| `array` of either | the options with ticks |
| `array` of plain strings | a line of words with commas between them, and quotes around one that has a comma in it: `"Smith, Jane", Bob` |

**A page to visit** (`mode: "url"`): the server wants something this app must
not see, such as a password or a card number, so the user goes to its website
and types it there.

A field of any other kind, a nested object say, or a mode the app doesn't know,
is refused as a whole. A form without the question the server needs answered
would be a wrong answer, not a partial one.

## The form

The modal is built from `AskUserQuestion`'s (`ui::elicit_view` over
`ui::ask_view`), so a page has its keys and its look. A single field is one
page, sent with Enter. Several get a page each under a strip of tabs, and a
review at the end:

```
 MCP server "docs" asks for input · every_field

 Tell us about yourself

 ←   ☐ Name    ☒ Nickname    ☐ Email   ✔ Submit   →

 Name
 Between 2 and 20 characters

 ❯ 2 to 20 characters

   Decline the request

 Enter to continue · Shift+Enter for newline · Tab to switch fields · Esc to cancel
```

- **What a field takes is checked when it is confirmed**, by the rules in its
  schema, and what is wrong is said under it in red: `Enter an email address`,
  `Enter at least 2 characters`, `This one is required`. A pattern this app's
  matcher can't read (a look-ahead) is left for the server to check.
- **A whole number is sent as it was typed**, `3.0` as `3`, or not at all. It may
  be an id, and one of more than 64 bits goes out as a float, which mostly means
  as another number: then the field says `Enter a number with fewer digits`.
- **A default is already there**, to be changed or sent as it is. An answer a
  field can do without is `· optional`, and a pick of one offers `Leave empty`.
- **Nothing is an answer where the server takes it.** A list that has to be
  there may still be empty unless its schema wants an item (`minItems`), and is
  sent as `[]`. A text may be too, but one with nothing in it is mostly one that
  wasn't typed yet: the first Enter says `This one is required — press Enter again
  to leave it empty`, and the second sends `""`. One the server suggests empty
  (`"default": ""`) is sent at once. The tab of such a field stays `☐`, and the
  review says `(none)` of it, so nothing is sent empty by mistake.
- **A default that is cleared is sent empty**, though the field may be left out: a
  server falls back on its default where a field isn't there. A number or a single
  pick has no empty value to send, and is left out.
- **Nothing is sent before the review.** It lists every answer, warns when a
  required one is missing, and `Submit answers` goes to the field that needs
  one instead of sending the rest.
- **What was typed stays** while the user goes round the tabs. The composer's
  draft was set aside when the question came, and is back when it goes.

| key | what it does |
| --- | --- |
| **↑/↓** | move through the rows |
| **Enter** | act on the highlighted one |
| **1**–**9** | pick a numbered row |
| **Space** | tick an option |
| **Tab**, **Shift+Tab** | the next field, the one before |
| **←/→** | the same, where no text takes them |
| **c** | copy the page's address |
| **Esc**, **Ctrl+C** | put the question away |

Ctrl+O and Ctrl+D open over it and come back to it, as they do over the other
two modals: what a server asks is often about something further up.

**Three answers, not two.** `Decline` is the user saying no, and Esc is the user
saying nothing. The protocol keeps them apart (`decline`, `cancel`), since a
server may offer another way after a no and ask again after the other.

## A page to visit

```
 MCP server "docs" asks you to open a page · connect_account

 Sign in to Example Co to connect your account

 https://example.com/lab/connect?account=demo

 ❯ 1. I've finished there
   2. Decline the request

 Enter to select · ↑/↓ to navigate · c to copy the link · Esc to cancel
```

A link a stranger's program hands over is a way to phish, so:

- **The app never opens it**, and never fetches it to look at it. It is a link
  to click or to copy with `c`.
- **The whole address is shown**, however long, with whose page it is in bold,
  port included. Only `http` and `https` are taken.
- **What is worth a second look is said in amber**: `The address has letters
  that can be look-alikes` (a name in another alphabet, shown in its `xn--`
  spelling), `What stands before the @ in the address says nothing about whose
  it is`, and `The connection is not encrypted`.
- **An address in a form or in a message is plain text**, never a link.

`I've finished there` says that the user went. The server sees for itself what
came of it. A server of the older protocol may say so on its own
(`notifications/elicitation/complete`), and the modal closes as if the row had
been picked.

## What is shown, and what the model reads

The answers are between the user and the server. **What was typed never reaches
the transcript, the rollout or the model.** What stays is that a question was
asked and how it went, as a note under the call's cell, or under the notice of its
end if the call went on in the background (`docs/extensions/mcp-tasks.md`):

- `User accepted “Deploy 2.4.1 to production?”`
- `User declined “…”`, `User dismissed “…”`
- `Nobody was there to answer “…”`, in a run with nobody there

The note is the cell's in the collapsed look too, one after another joined by
` · `, each question cut at 80 characters. The model is told of a no and of a
question put away in a line after the result, because what the server answers
then (`Not deployed: cancel`) doesn't say at whose hands. Of a yes it reads only
what the server makes of it.

What a server writes is made safe to paint first: control characters and the
marks that turn the reading direction round are taken out, and a message stops
at 20,000 characters.

**A secret the server repeats is named, not shown.** A call may have handed it
the value of one (`docs/slash-commands/secrets.md`), and its question reads
`<secret:DB_PASSWORD>` where that stood, in the modal and in the note
(`Elicitation::hide`). A default that holds one is left out, since a field sends
what it holds. A field's rules may have one too, and are kept as they are: what
goes in the field and what is wrong with it name the secret, and a pattern with
one in it isn't quoted (`Enter text in the form the server asks for`). One the
user types is on screen until they go on. The review names it, and the server
gets it as it was typed.

**A page with one in its address isn't shown at all.** Masked, the address would
lead elsewhere, and as it is the value would be on screen and, with `c`, in the
clipboard. The spec has a server put no credentials in one. So such a page is
something this app can't show, percent-encoded or not, found out before any
question of its round is asked: the call fails with that reason, a job in the
background is told to stop, and a legacy server's own request gets an error. None
of them repeats the value.

## How it travels

**2026-07-28: an answer that asks.** There a server never sends a request of its
own. It answers the call with `resultType: "input_required"`, what it wants
under keys of its choosing, and a `requestState` that is only its own business.
The client puts the questions to the user and makes the *same* request again, as
a new one, with the answers under the same keys and the state as it was given.
`tools/call`, `prompts/get` and `resources/read` may each do this, so a prompt or
a resource can ask as well as a tool (`McpManager::converse`,
`src/llm/mcp/manager/requests.rs`):

- **All the questions of a round are read before the first is put.** If one of
  them can't be asked the call fails with the reason, and the user hasn't
  answered the others for nothing.
- **One put away puts away the rest of its round**; a no doesn't, since the
  next question may not depend on it.
- **At most ten rounds** (`MAX_ROUNDS`), then `the server kept asking for more
  input`. The other clients stop there too.
- **A result with a state and no question** is a server that only wants to be
  asked again, one that sheds its load for instance. It is, after a quarter of
  a second, inside the same ten rounds.
- **The rounds share the call's time** (`ALTER_ZERO_MCP_TOOL_TIMEOUT_MS`). It goes
  by while the server has the request and between two tries, and stands still
  while the user is asked. A server can't make it longer by wanting to be asked
  again.
- **A state is echoed and never read, or kept.** One that has run out comes back
  as the server's error, which is the call's.

**2025-11-25 and older: a request of the server's.** It sends
`elicitation/create` over the connection while the call is open, and waits. The
reply goes back when the user answers (`Ear::asked`, `catalogs.rs`). Which call
made it ask, the protocol doesn't say, so the title doesn't either and no cell
carries a note. Such a question can outlive whoever asked it, in front of all
that comes after it. So it leaves the screen, with `docs no longer needs an
answer to “Which branch?”`, as soon as nobody waits for the answer:

- **The server takes it back** (`notifications/cancelled`; the older SDKs give up
  after a minute).
- **The connection ends.** The server exited, its stream broke, or the app let go
  of it. The transport lets go of its ear there and then (`Ears::close`): a
  question on screen holds the way back to its server, so waiting for the last
  hold on the connection to go would wait for the user.
- **Its call ends without an answer**, over streamable HTTP, where a question
  comes on the stream of the call it is for. That stream broke, or the call was
  given up. The server may be waiting still, so it is told that the question was
  put away.
- **The server has forgotten the session**, over streamable HTTP: it restarted, or
  tired of it, and answers with a 404. A reply would go to the session opened in
  its place, where nobody asked.

A server can also ask faster than anyone answers, so what it can have waiting is
bounded. One that asks for more is told so, not queued:

- **Sixteen questions of one connection** (`MAX_OPEN`, `catalogs.rs`), and as many
  of one server's tasks, which wait for room instead
  (`docs/extensions/mcp-tasks.md`). The next
  gets `16 questions are waiting for the user already` for an answer. One that is
  over counts until whoever has it lets go: a server that asks and takes it back
  at once has them all on their way to the screen.
- **256 KB in a question**, of either protocol (`MAX_QUESTION_BYTES`,
  `src/mcp/elicitation.rs`), and a kilobyte in the id it is asked under.
- **1,024 answers the server hasn't taken**, those to a `ping` among them
  (`MAX_ANSWERS`, `transport.rs`). A request past that gets none: a server that
  asked without end and never read its input took the app to 1.7 GB in six
  seconds. Over HTTP, where each answer is a connection of its own, sixteen go
  out at a time (`ANSWERS_AT_ONCE`).
- **The word that the user is done on a page** goes on once, and only of a page
  they are asked about still (`McpManager::page_done`).

Another way of asking there is an *error*, `-32042`, that names pages to visit
first: they are asked for, and the call is made once more.

**The clock stands still** while the user is asked. The time they take isn't the
server's, so no call times out over it.

**What the app says it can do** goes out as `elicitation: {form: {}, url: {}}`
among the client's capabilities, with every request of the newer protocol and
with `initialize` in the older one (`mcp::client_capabilities`). Sampling and
roots are not among them, and a server that asks for either is told so.

## Who can answer

- **One modal at a time.** A question that comes while another modal is open
  waits for its place. When that is free the agent's own questions go first, then
  the servers' in the order they came, then the permission prompts
  (`App::open_next_pending`): a server's patience may be the shortest, and the
  user is in the middle of what the agent asked.
- **A subagent's call can ask.** The title names the agent after the tool.
- **There is no idle clock**, unlike `AskUserQuestion`'s: giving up in the
  user's name would be an answer to a stranger. The turn waits, as it does at a
  permission prompt, and wakes no thread meanwhile.
- **With nobody there** (`-p`) every question is put away at once, and the model
  reads `The server asked “…”, and nobody can answer in this run`
  (`docs/cli/headless.md`).
- **Esc puts the question away, not the turn.** The call goes on with what the
  server makes of that. `/clear` and a turn stopped otherwise take the question
  with them.
- **No hook fires.** The reference has events of its own for this
  (`Elicitation`, `ElicitationResult`), which this app doesn't
  (`docs/extensions/hooks.md`).

## Where it lives

`src/mcp/elicitation.rs` is the pure half: the request, the rules of a field,
the answer's shape and the notes' words. `src/llm/mcp/question.rs` has the
question as it crosses from a worker to the screen, `McpQuestion`, which a
dropped one answers with *put away*. `src/app/elicit.rs` is the modal's state
and keys, and `src/ui/elicit_view.rs` paints it. `src/tui/mcp.rs` opens it on
`McpEvent::Question` and hands the answer back
(`Action::AnswerMcpQuestion`).

## Testing

- `src/mcp/elicitation.rs`: every kind of field, what each takes and refuses, the
  addresses worth a warning, the answer's shape and the notes.
- `src/llm/mcp/manager/requests.rs`: scripted servers that ask in rounds, ask for
  what can't be asked, ask without end, or take a question back, of either
  protocol.
- `src/llm/mcp/manager/catalogs.rs` and `src/llm/mcp/transport/`: an older
  server's questions, when each leaves the screen, and what one that asks without
  end gets.
- `src/app/tests/elicit.rs`: each key on each kind of page, the review, the queue
  with the other two modals, and the draft.
- `src/ui/tests/elicit_view.rs`: the pages, the caret, and short and narrow
  terminals.
- `scripts/smoke.sh 218`: the running app over two stdio servers. One of the newer
  protocol is sent a form's answers, which no request to the model holds, and one
  of the older takes its question back.
