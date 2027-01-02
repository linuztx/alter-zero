# Alter Zero telemetry collector

The server half of Alter Zero's usage telemetry and of its announcements.
`TELEMETRY.md` in the repository root states what is collected and how to turn
it off; `docs/distribution/telemetry.md` and
`docs/distribution/announcements.md` are the design. A **Cloudflare Worker**
over a **D1** table receives the app's anonymous daily ping and notes the
**country** the connection came from, never the address. It serves what you
have to say to everyone, takes what they answer, and is a small website for
you to read both on.

Nothing here depends on a package at runtime: plain ES modules, pages rendered
on the server with inline CSS, and two small scripts. The map and the font are
in the repository. Node's built-in runner covers all of it.

```
telemetry/
├── wrangler.toml              D1, rate-limit and asset bindings, retention cron
├── .dev.vars.example          local secret setup example; no working secrets
├── schema.sql                 the `pings`, `announcements` and `answers` tables
├── migrations/                what an older database needs, in order
├── public/                    the font, served beside the Worker
├── src/worker.js              the app's routes and the retention cron
├── src/lib.js                 a ping's validation, the stats document
├── src/stats.js               the queries behind it
├── src/announcements.js       the form, the feed, an answer's validation, results
├── src/announcement-store.js  their queries
├── src/announcement-api.js    the two routes the app calls for them
├── src/site.js                the website's routes, and who may be there
├── src/session.js             signing in, and the pages' content policy
├── src/page.js                the shell and the pieces every page is made of
├── src/overview.js            the numbers
├── src/announcement-views.js  the list, the answers, the door
├── src/announcement-form.js   writing and editing one
├── src/site-style.js          the look and its themes
├── src/site-client.js         keys, themes, the chart's readout, the preview
├── src/html.js                templates that escape by themselves
├── src/dot-map.js             the map, from world-dots.js
├── src/http.js, rate-limit.js, request-body.js
├── scripts/preview.js         the whole thing here, over made-up numbers
├── scripts/world-dots.js      turns the country outlines into the map's dots
└── test/
```

## Deploy

You need a Cloudflare account (the free plan is enough), a Node.js version
supported by Wrangler, and **Wrangler 4.36.0 or later**.

```bash
cd telemetry
npm install                       # wrangler, the Cloudflare CLI (or use `npx wrangler …` below)
npx wrangler login
npx wrangler d1 create alter-zero-telemetry
#   → paste the printed database_id into wrangler.toml
npm run db:init                   # creates the tables in the remote database
npm run secret:rate-limit         # required: generate and upload RATE_LIMIT_SECRET
npm run secret:token              # what you sign in with; announcements need it
npm run deploy
#   → prints https://alter-zero-telemetry.<your-subdomain>.workers.dev
```

**Already deployed?** Bring the database up first, then deploy; the new Worker
writes columns the old tables don't have:

```bash
npm run db:migrate                # the machine facts, and the announcements' tables
npm run secret:token              # if you never set one
npm run deploy
```

A database from before payload v2 also needs
`migrations/0001_platform.sql`, run before that one.

`secret:rate-limit` generates 32 random bytes and uploads their 64 hex
characters as the `RATE_LIMIT_SECRET` secret without printing the value.
Use a separate secret from `DASHBOARD_TOKEN`; do not place it in
`wrangler.toml` or commit it. A missing or invalid secret makes every route the
app calls return `503`.

Then make the app agree with the deployment: `telemetry::DEFAULT_ENDPOINT`
in `src/telemetry.rs` (repository root) must be that URL plus `/v1/ping`. It
ships as `https://alter-zero-telemetry.linuztx.workers.dev/v1/ping`; if
`wrangler deploy` printed something else — a different subdomain, a custom
domain — change the constant and rebuild. Until the two agree every ping
fails silently and the website stays empty.

To try a build against the collector before changing the constant:

```bash
ALTER_ZERO_TELEMETRY_URL=https://alter-zero-telemetry.<subdomain>.workers.dev/v1/ping alter-zero
```

## The website

Open `https://…workers.dev/` and sign in with the token. A browser stays signed
in for 30 days; a new token signs every one of them out. A bookmark can carry
it (`/?token=…`), and the address is cleaned as it signs you in.

- **Overview** (`o`): people today and how that compares with yesterday, over 7
  and 30 days, and every install seen. Below, the days one by one (point at a
  bar, or use ←/→), systems, countries, versions, and what the machines are:
  terminal, install method, cores, memory, and whether they run in WSL, a
  container or over SSH. `1` to `4` pick the window, and any `?days=` up to 365
  works.
- **Announcements** (`a`): everything you have said, what is live first.
  **New announcement** (`n`) writes a note, a yes or no, a poll or a question
  they answer in words, with the terminal beside the form drawing it as you
  type. Each one's page has the answers, the same split by system, country and
  version, and the replies. Every name there is a link that narrows the page
  to it. `e` exports what you are looking at as a spreadsheet, and `c` closes
  it.

`t` walks the themes: Mocha, Macchiato, Frappé, Latte, Nord, Dracula, and
System, which follows the browser. The choice stays in that browser. Every page
works without JavaScript too, less the keys and the preview.

Scripts use the same numbers as JSON, with the token in a header:

```bash
curl -s -H "Authorization: Bearer $TOKEN" https://alter-zero-telemetry.<subdomain>.workers.dev/v1/stats?days=7 | jq .today
curl -s -H "Authorization: Bearer $TOKEN" https://alter-zero-telemetry.<subdomain>.workers.dev/announcements/<id>.json | jq .options
```

With no token set, the overview and `/v1/stats` are public and the
announcement pages stay shut: what is written there shows in every install.

## What arrives, what is kept

The app sends

```json
{"v":3,"id":"…32 hex…","version":"0.27.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04","terminal":"kitty","install":"npm","cpus":8,"memory_gb":16,"runs_in":["ssh"]}
```

once per UTC day per install, and once more on the day the install is updated.
What each field is, and where the app reads it, is in `TELEMETRY.md`. Everything
after `arch` is optional: a platform without one leaves it out, and the older
payloads `v1` and `v2` are counted exactly as before. `cpus` and `memory_gb`
must be powers of two, which keeps the client's rounding a promise rather than
a habit. The Worker validates every field (anything else is a `400`, and a body
over 1 KiB a `413`) and keys the row on **its own** UTC date and the id. An
install's second ping on one day refreshes that row, so an update moves it onto
the new version. It adds the country Cloudflare's edge saw
(`request.cf.country`; `ZZ` when it had none).

An answer to an announcement is a row of its own, with the same country and
platform and **no install id**: see `docs/distribution/announcements.md`.

The client's address is not stored or logged. For abuse prevention, the
collector uses it in memory to derive a daily keyed digest, passed only to
Cloudflare's rate limiter. Neither the address nor digest enters D1 or the
response, and no mapping to install IDs is kept. Workers observability and
Logpush are explicitly disabled in `wrangler.toml`; keep them off, since
request logs containing headers would break that promise.

A cron (`17 3 * * *` UTC) deletes pings and answers older than `RETENTION_DAYS`
(400), and an announcement once it has been over for as long.

## Rate limits

`PING_RATE_LIMITER` allows **60 attempts per minute** per IPv4 address
or IPv6 `/64` prefix, for pings and for the app asking what is being said, each
counted on its own. `ANSWER_RATE_LIMITER` allows **20** for answers and for
attempts to sign in. This leaves room for multiple installs behind a shared
network while slowing repeated submissions. The check runs before reading
the body or using D1, so malformed attempts also consume the budget.
Cloudflare's counters are approximate and separate for each edge location;
this is not a global quota or protection against every distributed attack.

The key is an HMAC-SHA-256 digest of a scope, the server's UTC day, and the
normalized address or prefix, using `RATE_LIMIT_SECRET` (exactly 64 hex
characters encoding 32 random bytes). Keys change at UTC midnight and are
not joined to telemetry records. The `[[ratelimits]]` namespace in
`wrangler.toml` must be unique within your Cloudflare account unless you
intend another Worker to share the same counters.

The worker expects direct Cloudflare ingress and trusts `CF-Connecting-IP`,
never `X-Forwarded-For`. With Cloudflare's Pseudo IPv4 overwrite mode, it
uses `CF-Connecting-IPv6` only when the primary address is in `240.0.0.0/4`;
that case requires a valid original IPv6 address. Do not put an untrusted
same-zone Worker in front of it: such Workers can alter the apparent client
address. Requests forwarded by cross-zone Workers can share an address.

Refusals are JSON `{ "error": ... }`: `429` when limited, or `503` if the
secret, binding, trusted source address, or limiter is unavailable. Both
include `Retry-After: 60` and write no row. The body reader stops and cancels
once it exceeds **1,024 bytes**, even without `Content-Length` (`413`);
unreadable or invalid bodies return `400`. Responses remain `no-store`.
See the [design notes](../docs/distribution/telemetry.md#ping-abuse-prevention) for the
trust boundary and Cloudflare references.

## Trying it locally

From the `telemetry/` directory:

```bash
npm test                          # all of it, no network or wrangler
npm run preview                   # http://127.0.0.1:8788, over made-up numbers
```

The preview is the real Worker over an in-memory SQLite, so it needs Node 22.13
or later and nothing else. It prints an address that signs you in, a year of
made-up installs is already there, and `npm run preview -- --empty` starts with
none. Everything works: publish something, then point the app at it and answer.

```bash
ALTER_ZERO_TELEMETRY_URL=http://127.0.0.1:8788/v1/ping cargo run
```

Stopping it forgets everything.

The actual Worker needs a local `RATE_LIMIT_SECRET` as well as local D1.
The command below appends a fresh secret to the ignored `.dev.vars`,
preserves any existing `DASHBOARD_TOKEN`, and refuses to replace an existing
rate-limit secret. `.dev.vars.example` describes the expected fields; its
placeholder is not a working secret. Run this once from `telemetry/`:

```bash
node --input-type=module <<'NODE'
import { existsSync, readFileSync, appendFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
const path = '.dev.vars';
const current = existsSync(path) ? readFileSync(path, 'utf8') : '';
if (/^\s*RATE_LIMIT_SECRET\s*=/m.test(current)) {
  throw new Error('RATE_LIMIT_SECRET already exists; keep it or edit it explicitly');
}
appendFileSync(path, '\nRATE_LIMIT_SECRET=' + randomBytes(32).toString('hex') + '\n', { mode: 0o600 });
NODE
```

Then run the Worker:

```bash
npm run db:init:local && npm run dev   # the Worker in wrangler with a local D1, on http://localhost:8787
ALTER_ZERO_TELEMETRY_URL=http://localhost:8787/v1/ping alter-zero   # point a local build at it
```
