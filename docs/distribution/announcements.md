# Announcements — saying something to everyone, and reading what comes back

**The maintainer writes an announcement on the telemetry website; every
install with telemetry on shows it as one line above the text box;
`/announcements` opens it, and an answer goes back with the country and the
system it came from.** It is the one channel the project has to the people who
use it without asking who they are: there is no account, no address book and
no mailing list, and there still isn't one after this.

The client is `src/announcements.rs` (the pure half: the feed, the record of
what became of each, the answer), `src/app/announcements.rs` and
`src/ui/announcements_view.rs` (the line and the page) and
`src/tui/announcements.rs` (the requests and the file). The server is the
telemetry collector's (`docs/distribution/telemetry.md`): the same Worker and
database, two more routes and two more tables, and the pages to write with.
What leaves a user's machine is stated for them in `TELEMETRY.md`
*Announcements*; change one and re-read the other.

## The four kinds

| kind | what it asks | how it is answered |
| --- | --- | --- |
| **note** | nothing: news, a thank you, a warning | read, and Enter; with *comment* on, Tab writes a reply |
| **yes or no** | one question | `y` or `n`, or the rows and Enter |
| **poll** | a question with 2–8 answers | a digit, or the rows and Enter; *more than one* makes the rows checkboxes, *something else* adds a last row for the user's own words |
| **reply** | a question whose answer is words | a text field of several lines |

*Comment* adds a few words to a note, a yes or no or a poll (Tab opens the
field under the rows). Every kind can carry a longer text and one `https`
link, and can be aimed at systems and at versions.

Two things were left out on purpose. There is **no "seen" beacon**: an
announcement that reported back when it was merely shown would be tracking by
another name, so the website estimates its reach from the daily pings it
already has (*Reading the answers*). And there is **no free-form question
type** beyond these four: a page the client can't draw is a page an old client
shows wrong, so a kind a client doesn't know is skipped rather than guessed.

## In the app

### The line

```
  ● Alter Zero asks: What should we build next?  /announcements to answer
───────────────────────────────────────────────────────────────────────────────────
❯
───────────────────────────────────────────────────────────────────────────────────
```

One row, straight above the box, in the toast's seat (`ui::toast_line`): a
toast covers it for its seconds, so neither ever moves the box for the other.
It never takes a key. When the terminal is narrow it gives up who is asking,
then ` to answer`, then the end of the title, in that order; the command stays.

It is up only over the composer itself, while nothing runs: a turn, a page and
an overlay all put it away. And it **arrives** only where it can't surprise a
hand that is typing (`App::raise_announcement`, asked before the first frame
and at every loop bottom): out of the file with the first frame, or when the
app is idle and the box is empty. Once up it stays while the user types, since
a row that came and went with the draft would move the box on every first
letter. A note is `Alter Zero says: … /announcements to read`.

It goes for good once the announcement is answered, skipped or read, when the
maintainer closes it, or after **three different days** on which it was up
(`SHOWN_DAYS_MAX`): someone who has seen it on three days and not opened it
has answered. A session left open counts each new day it is still up.
`/announcements` still opens it while it is live.

### The page

`/announcements` opens in the composer's place, the newest waiting one first:

```
──────────────────────────────────────────────────────────────
  What should we build next?
  A question from the Alter Zero team · closes Jan 9

    1. Voice input
    2. Vim keys
    3. Shared sessions
    4. Something else, in my own words

  Sent with your answer: your country, Linux (Ubuntu 24.04),
  x86_64 and version 0.26.0. No name, no install id.

  ↑/↓ to choose · Esc to skip
──────────────────────────────────────────────────────────────
```

**Nothing is chosen until the user chooses it.** A row highlighted from the
start would be sent by the Enter that opened the page, pressed twice, and a
poll read for what people want would count every such slip for its first
answer. So no row has the `❯` until ↑ or ↓ gives it one, as over `/cd`'s band,
and Enter before that says `Choose an answer first`. Rows to tick do start on
the first, since Enter alone sends none of them. The hint offers Enter once
there is something for it to send.

| keys | do |
| --- | --- |
| `y` `n`, or a digit | answer at once; where several answers can go together a digit ticks one |
| ↑/↓, then Enter | choose a row and send it (they wrap; Home and End jump) |
| Space | tick the row, where several can go together |
| Tab | open and leave the field for a comment or a reply |
| any letter on *something else* | start writing it |
| Enter in a field | send; Shift+Enter and Ctrl+J start a new line |
| ←/→ | go through the others, also from a field with nothing in it |
| `c` | copy the link |
| Esc | leave the field; else skip a question, or put a note away as read |
| Ctrl+C | close the page and leave it waiting |

What is sent is on the page, in the words of this machine, before anything is
sent; on a note it appears once a reply is begun, since reading one sends
nothing. While an answer goes the page says `Sending…`, and it can be left. A
failure stays on the page with the words kept (`Couldn't send it: the server
answered 500`) and Enter tries again; whoever has left hears of it in a toast.
A success says `Answer sent — thank you` and goes on to the next one that
waits, past the end to those that were passed over, or closes the page.

Several are counted in the title's dim row, `2 of 3`, and they **keep their
places** while the page is open. News comes last in the row, and the one on
the page stays as it is even if it is closed meanwhile, so no key that answers
a question is ever one frame away from answering another
(`App::set_announcements`).

What was picked and written but not sent is there when the page opens again,
for as long as the session runs. With nothing waiting the command opens the
newest again with the answer that was given marked `✔`, and sending from there
**changes** that answer rather than adding one. A stored secret's value typed
into an answer is masked before it leaves, as it is in a message
(`docs/slash-commands/secrets.md`).

Opening the page also asks the collector for news, so the maintainer can read
their own announcement a second after writing it; that is a request the user
asked for, and it is the only one beyond the daily check.

Nothing here enters `history`, the rollout or the model's context. An
announcement is the project talking to the user, not part of the work.

### When it asks the collector

Once per UTC day, and once more after an update, on a detached worker after the
first frame, like the ping and the update check — and **only behind the
telemetry notice**: no install contacts the collector for announcements before
it has been told that it will. A turn start that opens a new day checks again,
for the session left open for a week. Only an answer is written down as the
day's check, so a launch without a network leaves it to the next one; within a
session it is one try a day. A headless run never asks; it has no screen to
show one on.

The request is a plain `GET` with the `alter-zero/{version}` user agent: no
install id, no system, no version in the query. The answer is the same for
everyone, and which of them is *for this install* is decided here
(`Announcement::is_for`), so the server never learns who was shown what.

### Turning it off

| how | scope |
| --- | --- |
| **`/settings` → Announcements** | permanent, for this user |
| **`ALTER_ZERO_ANNOUNCEMENTS=0`** | this run |
| **telemetry off, by any of its doors** | the app never contacts the collector at all, so there is nothing to show |

The row reads `unavailable` and says why when telemetry is off or the variable
forbids it, as Telemetry's own does.

### `announcements.json`

`{config_home}/announcements.json`: the switch, the last day and version that
checked, the live announcements as last received (so a launch can show the
line on its first frame), and one record per announcement: the days its line
was up, whether it was answered, skipped or read, and for an answer its random
**response id** with what was sent. The response id is drawn for that one
announcement and is never the install id, so two answers by one person can't
be tied together, nor to their pings; it exists so that changing an answer
changes it. It is written before the answer is sent, so a try whose reply was
lost is sent again as the same answer.

What becomes of an announcement is one `Change`. `App` applies it to the copy
it draws from and hands it to the boundary, which applies the same one to the
file as it is at that moment, so two sessions that deal with two announcements
both stay dealt with, and what the other session did shows here. A record
outlives its announcement: one that is closed and reopened isn't asked twice.

### Untrusted text

The collector is a server on the internet, and what it says is drawn on a
terminal. `Announcement::clean` is the gate: control characters and the
bidirectional overrides go, lengths and counts are capped, a link must be
`https` and is printed whole, and an announcement that doesn't survive that is
dropped. The app never opens a link or runs anything on its own.

## On the website

### Writing one

**Announcements → New announcement** (`n` on any page): pick the kind, write
the title, and the panel beside the form draws the line and the page as the
app will, as you type. Publishing makes it live at once; each install shows it
when it next checks, so most of a day's users see it within a day.

Title, text, link, audience and closing day can be edited while it is live.
What is being *asked* (the kind, the answers, more than one, something else)
is fixed from the first answer on, since changing it would change what people
already said. **Close** ends it, **Reopen** undoes that, and **Delete** takes
it and its answers away for good.

### Reading the answers

Each announcement has a page: every answer's share and count, the same split
by system, the countries, and the replies drawn as the app draws a message,
each over the choice, country, system and version it came with. A country, a
system, a version or an answer is a link that narrows the whole page to it, so
"what do Mac users in Germany say" is two clicks. `Export csv` and `json` give
the rows.

*People* is the number of distinct installs that pinged since it opened and
match its audience: who *could* have seen it, from numbers the collector
already had. It is an upper bound, and the page says "active since it opened"
rather than "saw it".

Answers are unauthenticated, as pings are: someone who wants to can post
several. Read a result as a sample of people who like to answer, never as an
election.

### Signing in

Writing and reading need the `DASHBOARD_TOKEN` secret, **always**. The overview
stays as public as it was when no token is set, but announcements never are:
the page to write on decides what appears on every user's screen, and the
replies were written to the maintainer. Without a token those pages say how to
set one and do nothing else.

Signing in sets a cookie that holds an expiry and an HMAC of it keyed on the
token, so there is no session table, and a new token signs every browser out.
It is `HttpOnly`, `Secure` and `SameSite=Lax`, and every change is a `POST`
whose `Origin` must be this site. A `?token=` link still works for a bookmark,
but it signs in and then drops the token from the address. Scripts keep using
`Authorization: Bearer`.

## Routes

| route | who | does |
| --- | --- | --- |
| `GET /v1/announcements` | the app | the live announcements as JSON, newest first, the same for everyone |
| `POST /v1/answers` | the app | one answer: validated against the announcement it names, filed under `(announcement, response)` with the edge's country. `204`; `400` malformed; `404` unknown; `410` closed; `413` over 16 KiB; `429` limited; `503` when the limiter isn't configured |
| `GET /announcements`, `/announcements/new`, `/announcements/{id}`, `/announcements/{id}/edit` | you, signed in | the pages |
| `GET /announcements/{id}.csv`, `.json` | you, signed in or `Bearer` | every answer, with the page's filters |
| `POST /announcements`, `/announcements/{id}`, `…/close`, `…/reopen`, `…/delete`, `…/answers/{response}/delete` | you, signed in | the changes |
| `GET`, `POST /signin`, `POST /signout` | you | the cookie |

The app's two routes and the sign-in share the ping's rate limiting
(`docs/distribution/telemetry.md` *Ping abuse prevention*), each under its own
scope, and the feed's `GET` is limited because it reads the database.

## The answer on the wire

```json
{"v":1,"announcement":"k3v9q2m7x1pd","response":"5b0e…32 hex…","choices":[1],"text":"hjkl in the text box","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04"}
```

`choices` are the answers' positions from 0; one past the last is *something
else*, and then `text` is that answer. Otherwise `text` is the comment or the
reply, at most 2,000 characters. The five platform fields are the ping's own,
read the same way; the machine facts the ping also carries (its terminal, its
size) stay out of an answer, where a small group could be singled out by them.

## Tests

`cd telemetry && node --test` covers the routes, the SQL against a real SQLite,
the sign-in and the pages; `cargo test --lib announcements` the pure half, the
keys and the rendering. `scripts/smoke.sh 225` runs the app against a local
stand-in collector: the line, each kind answered and what was sent, a refused
answer sent again, a skip, and the runs with telemetry off that contact
nothing. To try it by hand, run the website on this machine
(`telemetry/README.md` *Trying it locally*) and point the app at it
with `ALTER_ZERO_TELEMETRY_URL`.
