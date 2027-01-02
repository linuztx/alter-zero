# Announcements: telling and asking every user

The author writes something on the telemetry website; every running copy of
the app shows it over its empty input box, and whoever wants to answers it
from the terminal. The answers come back to the same website with the country
and the system they came from.

```
● Would you use a plugin marketplace?
  ⎿  A question from the author · Enter to answer · Esc to hide

──────────────────────────────────────────────────────────────────────────────
❯
──────────────────────────────────────────────────────────────────────────────
```

Enter opens it in the box's place:

```
──────────────────────────────────────────────────────────────────────────────
  Would you use a plugin marketplace?
  From the author of Alter Zero · open until Jan 16

  One place to browse and install.

  ❯ 1. Yes ✓
    2. No

    Add a note, if you like

  Sent with your app version, system and country, and nothing else about you

  y/n answer  tab note  enter send  esc close
──────────────────────────────────────────────────────────────────────────────
```

Four parts, each testable alone:

| part | where |
|---|---|
| what an announcement and an answer are, the file, the two requests | `src/announcements.rs` |
| the line's and the page's state and keys | `src/app/announcements.rs` |
| what they look like | `src/ui/announcements_view.rs` |
| the day's request, the file, sending | `src/tui/announcements.rs` |

The collector's side is `telemetry/src/announcements.js` (what may be
published and answered), `announcement-routes.js` (the routes and the
queries) and `announcements-page.js` (the author's pages), over the two
tables in `telemetry/schema.sql`.

## The kinds

| kind | asks for | keys |
|---|---|---|
| `notice` | nothing: it only says something | Enter or Esc closes it |
| `yes_no` | yes or no | `y`, `n`, or ↑/↓ |
| `choice` | one of two to eight | a digit, or ↑/↓ |
| `choices` | any of two to eight | a digit or Space marks, ↑/↓ move |
| `rating` | one to five | a digit, or ←/→ |
| `text` | a written reply, up to 2,000 characters | the input box's own |

Every question but `text` can also take a **note**, a written reply beside the
answer, which Tab turns to. A note may go alone: "it
depends" is an answer too.

A kind is a name on the wire. A build that doesn't know one skips that
announcement and keeps the rest (`announcements::readable`), so a new kind can
be published while old builds are still around; the website's form can also aim
an announcement at a system or at a version and up.

## The line

It shows only over an idle conversation with nothing else to say: no turn, no
page, no agent's session, no tasks left over (`App::announcement_line`). It
takes the slot the tasks left over would
(`docs/architecture/strip-flow.md`), two rows and a gap.

**It never takes a key meant for a prompt.** Enter opens it and Esc puts it
away only while the box is empty and nothing hangs off it
(`App::announcement_takes_keys`). With a draft in the box its second row names
the command instead (`/announcements to answer`), since both keys are the
draft's then. Three other arrivals were weighed and the user chose this one: a
page that opens at launch gets more answers and stands between people and
their work; a card under the banner, like the update notice, needs a command
to answer and scrolls away.

**It is for the moment before the work starts.** Once a message is sent past
it the line is gone until the next launch (`App::pass_announcement`), rather
than back in the pause after every reply. Esc puts it away for good, and says
that `/announcements` still has it. An answer, or opening a notice, ends it
too. One that arrives later in the day, in a session left open, gets its own
turn.

## The page

Built from two siblings: `/archive`'s numbered answers
(`archive_view::answer_line`) and the `/secrets` form's field, whose text is
the page's own and never the input box's.

- **Nothing is picked until the user picks it.** A `choice` page opens with no
  row highlighted, because Enter twice (open, then a reflex) would send the
  first choice, and a poll that counts reflexes is worse than none. Enter with
  nothing picked says `Pick an answer first`.
- Where one answer is asked for, the highlighted row **is** the answer, as on
  any other numbered page here. The `✓` stays on it when the `❯` moves on to
  the note. Going back from the note returns to the one picked.
- The dim line over the hint says what goes with an answer before it goes.
  While it is on its way the line reads `Sending…` and the page takes only
  Esc. If it can't go, the reason takes the line, in red, and everything
  written is still there for another Enter.
- A stored secret typed into a reply leaves as its placeholder, as it would in
  a message (`docs/slash-commands/secrets.md` *What the user types*).
- On a short terminal the page sheds what an answer doesn't need: who asks,
  then the details, and only then the line that says what goes with an answer,
  and the question. A notice keeps its details, which are all it says, and
  flows (`docs/architecture/view-flow.md`).

`/announcements` opens the only live one, or a list when there are several,
and works mid-turn. An answered question can be opened again and answered
differently: the new answer takes the old one's place.

## What goes over the network

**The request**, once per UTC day after the first frame, and when a session
left open starts a turn on a new day:

```
GET https://alter-zero-telemetry.linuztx.workers.dev/v1/announcements
User-Agent: alter-zero/0.26.0
```

Nothing else: no id, no query string, no body. Who an announcement is for is
decided in the app (`Announcement::is_for`), so the collector is never told
the system or asked on a reader's behalf. The day is recorded before the
request goes, as the update check does (`docs/distribution/update.md`), so a
collector that is down costs one attempt a day and the user sees nothing.

```json
{"announcements":[{"id":"0123456789abcdef","kind":"yes_no","title":"Would you use a plugin marketplace?","body":"One place to browse and install.","options":["Yes","No"],"reply":true,"ends":"2027-01-16"}]}
```

What comes back is somebody's text on the user's screen, so it is held to the
collector's own limits again and stripped of what a terminal acts on or a
reader can't see (`announcements::visible`). Nothing in it is run, opened or
given to a model.

**An answer** goes only when the user presses Enter on one:

```json
{"v":1,"announcement":"0123456789abcdef","id":"6f1c…7980","picks":[0],"text":"only if it's fast","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04"}
```

`picks` counts into the announcement's own `options`. The platform fields are
the ping's (`docs/distribution/telemetry.md` *The platform*), and the country
is read at the edge, never sent. **`id` is not the install id.** It is drawn
at random for this one announcement and kept in `announcements.json`, so a
resend or a changed answer replaces the first instead of counting twice, and
nothing ties an answer to the daily pings or to another answer. That is a
promise the page makes in one line, and
`an_answer_carries_exactly_these_fields` pins the body it is about.

## The switch

**Announcements** in `/settings`, or `ALTER_ZERO_ANNOUNCEMENTS=0` for a run.
The setting is per user and lives in `announcements.json`, like the update
check's; the variable makes the row *unavailable*, so nothing in the app can
turn them back on for that run.

They are **not** telemetry's to turn off: someone who set `DO_NOT_TRACK` still
hears the news. The request measures nobody, as the update check doesn't, and
an answer is something a person decides to send while a line above the key says
what it carries.

Without a config home there is nowhere to keep what was answered, so there are
none. A headless run (`-p`) never asks.

## `announcements.json`

```json
{
  "enabled": true,
  "last_check_day": "2027-01-02",
  "live": [{"id": "0123456789abcdef", "kind": "yes_no", "…": "…"}],
  "seen": [{"id": "0123456789abcdef", "hidden": false, "answered": true, "reply_id": "6f1c…7980"}]
}
```

`live` is what the last request brought, so the next launch shows the line at
once and offline. Each entry is read on its own: one a build can't read costs
itself and never the switch beside it, or a newer build's file would turn
announcements back on for someone who turned them off. `seen` keeps the last
fifty.

## The collector

| route | who | does |
|---|---|---|
| `GET /v1/announcements` | the app | the live ones, newest first, five at most |
| `POST /v1/answers` | the app | checks an answer against its announcement and keeps it: `204`, or `410` once it is closed |
| `GET /announcements`, `/announcements/new`, `/announcements/{id}` | you | the list, the form with its live terminal preview, and an announcement's results |
| `GET /v1/announcements/{id}`, `{id}.csv` | you | the results as JSON, and every answer for a spreadsheet |
| `POST /announcements`, `/announcements/{id}` | you | publish, keep a draft, close early, delete |

The author's routes need `DASHBOARD_TOKEN` to be set, whatever the dashboard
does without one: publishing to everyone's terminal is never open. The two
public routes have a rate limit each (`docs/distribution/telemetry.md` *Ping
abuse prevention*), the answers' under its own scope, so a flood of one can't
spend the other's budget.

Results show the picks as bars with their shares, the countries and systems
the answers came from, and the written replies with where each came from,
filtered by country or system. Deleting an announcement deletes its answers. The
daily job that deletes old pings deletes answers older than `RETENTION_DAYS`
and announcements that closed that long ago.

`ALTER_ZERO_ANNOUNCEMENTS_URL` points a build at another collector, as
`ALTER_ZERO_TELEMETRY_URL` does for the ping.

## Testing

- **Pure** (`src/announcements.rs`): the feed read entry by entry, what is
  stripped, who one is for, the file's leniency and bounds, the reply id, the
  answer's exact fields.
- **Keys** (`src/app/tests/announcements.rs`) and **looks**
  (`src/ui/tests/announcements_view.rs`): the line's manners, each kind's
  keys, every state's frame, the ladder on short terminals, the caret.
- **Collector** (`telemetry/test/announcements.test.js`,
  `announcement-routes.test.js`): validation edge by edge, and the routes over
  a real SQLite with the real schema.
- **Boundary** (`scripts/smoke.sh` Phase 225): a stub collector; the request
  that carries nothing, the line, a draft's keys, a refused answer kept and
  sent again under the same id, the relaunch, the list, and the switch.
