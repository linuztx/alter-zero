# The `Skill` tool

Claude Code's skills, ported: folders of authored markdown the model can pull
into the conversation on demand. A skill is a *prompt* — domain knowledge,
a checklist, a workflow — that costs nothing until it is needed, because only
its one-line description sits in the context until the model asks for the body.

```
● Skill(dataviz)
  ⎿  Successfully loaded skill
```

That cell is the whole visible surface. What the *model* reads is the skill's
entire `SKILL.md` body; what the *user* sees is one green line saying it
loaded. The split is the point — a 400-line skill would otherwise dump itself
into the transcript every time it is used. Once loaded, the model reuses the
instructions while they remain in its context: the body closes on a line
telling it not to load the skill again, and a repeated call returns a short
reminder instead of another copy of the body.

## On disk

A skill is a **directory** holding a `SKILL.md`, exactly the reference's
layout (`loadSkillsDir.ts` supports the directory form only, and so do we):

```
<root>/<skill-name>/SKILL.md
```

`SKILL.md` is YAML frontmatter over a markdown body:

```markdown
---
name: dataviz
description: Use when creating any chart, graph, plot or dashboard. Covers
  palette choice, axis and legend rules, and the stat-tile layout.
---

# Data visualization

Read `references/palette.md` before choosing colors…
```

`description` is required — it is the only thing the model sees before
invoking, so a skill without one could never be chosen (both references treat
a missing description as a load error, and so do we). `name` is optional and
defaults to the directory name; when present it must match `^[a-z0-9]+(-[a-z0-9]+)*$`
and be ≤ 64 characters, so a name is always safe to print, to match against a
tool argument, and to type after a `/`.

Anything else in the frontmatter is **ignored, not rejected** — a skill
authored for Claude Code carrying `allowed-tools:`, `model:`, `version:` or
`when_to_use:` loads here unchanged, minus the behaviour we don't implement.
That is deliberate: the ecosystem's skills are the reason to have skills at
all, and refusing to parse a file over a key we don't use would lock them out.

Three more keys are read. `when_to_use` is appended to the description in the
listing, as the reference does: it is pure prose, so it costs nothing. The
other two say who may start the skill, which is the table in
`docs/input/slash-skills.md` *Who may start one*:
`disable-model-invocation: true` leaves it to the user, and `user-invocable:
false` leaves it to the model.

### Roots

In precedence order — the **first** root to claim a name wins, so a project
can shadow a personal skill of the same name, and a subdirectory can shadow
its own project:

| # | Root | Scope |
|---|------|-------|
| 1 | `<dir>/.alter-zero/skills` | each directory from the cwd up to the project root, nearest first |
| 2 | `<dir>/.agents/skills` | the same directories, shared with Codex (`docs/config/agents-dir.md`) |
| 3 | `<dir>/.claude/skills` | the same directories (compat) |
| 4 | `{config_home}/skills` | personal (`~/.alter-zero/skills`) |
| 5 | `~/.agents/skills` | personal, shared with Codex |
| 6 | `~/.claude/skills` | personal (compat) |

Rows 1–3 repeat for **every directory from the cwd up to the project root**:
the cwd's three, then its parent's, up to and including the project root's.
The project root is the nearest `.git` ancestor
(`project_doc::find_project_root`), and the directories are the ones
`AGENTS.md` discovery reads (`project_doc::doc_chain`), nearest first.
Without a project root the cwd alone is read. Launched at the repo root, the
walk reads that one directory's three roots. Launched in
`repo/packages/web/src`, it still finds `packages/web/.agents/skills` and
`repo/.claude/skills`; a skill is a property of the project, not of whichever
directory you happened to start in. The nearer directory keeps precedence
over the farther one for the same reason project keeps it over personal: the
more specific root wins. This walk is Codex's rule for `.agents/skills`. It
replaced reading only the cwd and the project root, so a directory nested two
deep used to miss the ones between.

Within one directory `.agents/skills` comes after our own `.alter-zero/skills`
and ahead of Claude Code's `.claude/skills`. `.agents/` is the directory
every agent is meant to share, so it outranks another product's own
(`docs/config/agents-dir.md`).

A path is listed once, where it first appears. Launched in `~`, the cwd's three
rows *are* the personal three, and `/skills` used to name each directory
twice.

The personal root hangs off the **config home**, so it follows
`ALTER_ZERO_CONFIG_DIR` exactly like `hooks.json`, `permissions.json`,
`settings.json` and `config.json` do — one rule for where per-user state
lives, rather than a second one reading `$HOME` directly.

`ALTER_ZERO_SKILLS_DIR` **replaces** the whole list rather than adding to it.
That is the convention every other `*_DIR`/`*_FILE` override here follows
(`ALTER_ZERO_CHECKPOINTS_DIR`, `ALTER_ZERO_HOOKS_FILE`), and it is the only
shape that can make a test run hermetic: a merely-prepended root still leaves
the developer's own `~/.claude/skills` in every session, which is exactly how
`smoke.sh` Phase 36 broke on the first full run — a real personal skill's
listing displaced the context rows that phase asserts on. The suite now points
the variable at an empty temp dir.

The `.claude/` rows are the pragmatic half of the design: skills are portable
markdown with no tool-specific behaviour in them, the ecosystem writes them to
`.claude/skills`, and reading that directory costs one `read_dir` that usually
returns `NotFound`. A user who has already written skills for Claude Code gets
them here for free.

The `.agents/` rows are the same bargain made with Codex, which reads skills
from `~/.agents/skills` and from `.agents/skills` in each directory of the
project (`docs/config/agents-dir.md`). A repository that ships skills for Codex
offers them here unchanged. The one difference is depth. Codex looks for a
`SKILL.md` up to six directories below a root, while the walk here reads
`<root>/<name>/SKILL.md` only. That is the layout this page and
`skill-creator` teach, and it keeps the per-turn rescan to one `read_dir` per
root.

The project rows sit deliberately **outside** the startup review that guards
the project's hooks and MCP servers (`docs/config/config-review.md`): a `SKILL.md`
is inert markdown until the model explicitly loads it, and any command in a
loaded body still meets the permission gate like every other tool call —
there is nothing here that executes on discovery.

Installed **plugins** add skills too (`docs/extensions/plugins.md`): each plugin's
skills and commands, named `{plugin}:{name}` so they never collide with a
root's, appended after the walk at bootstrap and at every rescan — so
`ALTER_ZERO_SKILLS_DIR`, which replaces the roots, does not hide them. A
plugin's skill is loaded and listed like any other; one in the Agent
Plugins format is read strictly (its frontmatter must name it as its
directory does, and describe it), and its body's `${CLAUDE_PLUGIN_ROOT}` /
`${PLUGIN_ROOT}` (and `…_DATA`) are its plugin's directories
(`skills::render_skill`). `LoadedSkills` keys on the `SKILL.md` file, so two
skills that share a name in different places are told apart.

**MCP servers** bring skills as well (`docs/extensions/mcp-skills.md`):
`{server}:{name}`, in the same registry (`ServedSkills`, after the ones found
here, which keep a name both have) and in the same menus. What this page says of
a skill holds for them, except where their coming from somebody else matters: the
listing keeps them apart, one the model wants is asked about, and their files are
read from the server and checked rather than opened.

### Built-in skills

Six skills ship with the binary: **`skill-creator`**, **`web-search`**,
**`yt-dlp`**, **`flaredantic`**, **`alter-zero`** and **`imagegen`**. All use
the same seed and discovery path described below; `imagegen` alone is withheld
from discovery while the session does not offer its tool.

**Their prompts are short.** A loaded body stays in the conversation, so a long
one costs tokens on every request and buries the rules it was loaded for. A
built-in's `SKILL.md` says what to do, in order, with the real commands, then the
rules that are easy to get wrong. It leaves out what the model already knows, and
the reasons for its rules, which are on this page. Detail needed only sometimes
goes in a file beside it, and the body says when to read that one.
`every_built_in_prompt_is_short` holds each `SKILL.md` to 5 KiB. Two have more
room: `alter-zero`'s (9 KiB) carries the links, the guide map and the donation
addresses, and `imagegen`'s (20 KiB) is Codex's own, kept whole for the design
guidance a prompt is written from (`docs/tools/imagegen.md` *The skill*).

#### `skill-creator`

**`skill-creator`** teaches this
format — the frontmatter contract, where to write the folder, how to word a
description that actually triggers, and how to update an existing skill
without clobbering it. It opens on one small skill shown whole, since a model
copies a shape better than it follows a description of one. The limits, the
example and the order of the folders are held to the loader's own by
`skill_creator_teaches_the_loaders_own_rules`,
`the_skill_that_skill_creator_shows_is_one_the_loader_takes` and
`skill_creator_lists_the_folders_in_the_order_the_walk_reads_them`.

It exists because the format is *ours*. A model asked to "write me a skill"
without it writes something plausible — a lone `my-skill.md` at a root, an
`allowed-tools:` line it expects to be honoured, a description that reads like
a persona — and every one of those fails silently: the walk only looks for
`<root>/<name>/SKILL.md`, and a skill that is never listed is a skill that is
never chosen. The rules are cheap to state and impossible to guess.

Authored in `prompts/skills/<name>/` and `include_str!`'d beside every
other markdown this crate carries, then **written into `{config_home}/skills`
at startup when the file is absent** — the agent definitions' rule
(`docs/agents/subagents.md`), for the agent definitions' reasons: a default that is a
real file on disk can be read, edited and diffed, and a release that improves
it ships the improvement — to every install that left it unedited, whose copy
the next launch replaces (`docs/extensions/builtin-updates.md`). `every_authored_built_in_file_is_embedded` keeps the
directory and the embedded list in step: a file authored under
`prompts/skills/` but left out of `BUILTIN_SKILL_FILES` fails the test suite
instead of quietly missing from every install (a script's `test_*` unit tests
stay out on purpose). The seed runs *before* the walk, so the session that
installed the app can already use it. An edited copy is never overwritten
(when a release changes a file you edited, its new version is written beside
yours as `<file>.new`); a deleted file comes back next launch, so the
off-switch is `/skills` (which persists) rather than `rm -rf`.

One difference from the agent definitions: `ALTER_ZERO_SKILLS_DIR` is **never
seeded into**. That variable replaces the root list — it says "these are the
skills, and only these" — and a built-in skill is a convenience the session
works without, where a built-in *agent type* has to resolve because
`general-purpose` is the `agent` schema's default. So the override is honoured
literally: nothing of ours is written into a directory the user curates, and a
hermetic run (`smoke.sh`) keeps the empty root it made.

#### Why `skill-creator` is two files

The skill is a directory holding `SKILL.md` **and** `reference.md`, and the
split is forced by the loader itself. A body is rendered through the
`${…SKILL_DIR}` expansion before the model sees it — so a body that
*documents* those tokens has them rewritten out from under it. The first live
run of an earlier draft is the evidence: the sentence naming both
`${…SKILL_DIR}` spellings arrived as the same absolute path twice, explaining
nothing. (`$ARGUMENTS` was caught by the very same trap in that run, reaching
the model as `` `create commit-style` ``; retiring the `args` parameter is
what makes that token safe in a body today, and the skill-dir pair the only
one left that is not.)

Detail that has to survive verbatim therefore lives in a sibling file the
model **reads** — which is also the multi-file pattern the skill teaches, so
the built-in demonstrates it rather than only describing it.
`no_built_in_body_carries_a_placeholder_the_loader_would_eat` keeps a body
from re-acquiring one: it renders every built-in and requires the body back
byte-for-byte.

#### `web-search`

**`web-search`** finds current sources and reads pages, PDFs included. It is a
short `SKILL.md` and one script, `search.py`: Python's standard library only,
with no API key and nothing to install. Mention `$web-search`, or ask to search
the web and let the description select it.

```
python3 search.py [-n N] [--objective TEXT] [--max-chars N] [--provider NAME] QUERY
python3 search.py --fetch URL [--max-chars N] [--provider NAME]
```

**One command asks five providers.** The script asks them in turn and stops at
the first that answers; stderr has a line for each one before it, saying why it
didn't. The skill used to ship a script per provider, six files with a shared
client, and a body that explained when to move from one to the next. That made
the fallback the model's job: it had to read a failure, pick the next script and
learn its options, and a body long enough to teach that was mostly about the
providers. `--provider` still asks a single one, for a second opinion on a thin
result.

| Provider | Reaches | Free tier | Optional key |
| --- | --- | --- | --- |
| `keenable` | `https://api.keenable.ai/mcp`: `search_web_pages`, `fetch_page_content` | an hourly quota per address, shared by search and fetch | `KEENABLE_API_KEY` |
| `exa` | `https://mcp.exa.ai/mcp`: `web_search_exa`, `web_fetch_exa` | a daily quota per address; a shared cloud address may get none | `EXA_API_KEY` |
| `parallel` | `https://search.parallel.ai/mcp`: `web_search`, `web_fetch` | rate limited per `session_id` | `PARALLEL_API_KEY` |
| `tavily` | `https://mcp.tavily.com/mcp/`: `tavily_search`, `tavily_extract` | a monthly quota per address | `TAVILY_API_KEY` |
| `jina` | Jina Reader, `https://r.jina.ai/`, reading the page, or Yahoo's results page for a search | about 20 requests a minute | `JINA_API_KEY` |

The quotas are independent, so a spent one leaves the others to answer. The
first four are hosted MCP servers, called with one bare JSON-RPC `tools/call`
POST: none of them asks for a handshake or a transport session first.

**The answer has one shape whoever gave it**: a title, a URL and a date where
there is one, then the text, results separated by a rule. A search gives five
results, or as many as `-n` says, up to ten. The body says so and its example
passes no `-n`: a model copies the example, so a number there would be the real
default. A search result is cut at 1200 characters and a page at 4000, and
`--max-chars` moves either. A cut text says so on its last line, or a model takes
the start of a page for all of it, and a page's line says what reads the rest:
`[cut at 4000 of 65241 characters: --max-chars reads more]`, or `another
--provider reads more` where the provider stopped well short of the limit and has
no more to send. A search result's line names neither, since its page is there to
open.

**What each provider was seen to answer** is what the script handles and
`test_search.py` holds it to:

- **Keenable** opens a result with a request to send its `session_id` back, and
  cuts a page itself, ending it on `...` with the total beside it. No results is
  an empty list. A spent quota is an `isError` result with `Retry after: Ns` in
  its text and no header. Its key goes in `X-API-Key`, since it reads a bearer
  token as an OAuth sign-in, and a keyless call names the app in
  `X-Keenable-Title`, as its docs ask. An objective past 1000 characters is an
  error.
- **Exa** answers in one server-sent event, as text rather than JSON, and says in
  words that it found nothing (*No search results found. Please try a different
  query.*), with no error. So text with no `URL:` in it is a reason, not an
  answer: taken for one, it ended the search there. Cloudflare in front of Exa
  refuses urllib's default user agent (error 1010), so every request names
  itself. A spent quota is HTTP 429, or a flagged result
  (`_meta["ai.exa/rateLimited"]`) advising the assistant what to tell the user. A
  page stops at 40,000 bytes whatever was asked for, with a note naming a tool the
  model doesn't have; the script replaces the note with its own, which gives no
  total because Exa sends none.
- **Parallel** has no way to ask for a number of results and sends ten, so the
  script keeps the first `-n`. It needs an objective and gets the query when there
  is none. A page comes back as excerpts unless `full_content` asks for all of it.
  A spent quota is HTTP 200 with a JSON-RPC error, and a page it could not read is
  in the document's `errors`.
- **Tavily** answers a keyless call with a 401 OAuth challenge unless it carries
  `X-Tavily-Access-Mode: keyless`. Its failures are ordinary HTTP 200 answers: a
  spent quota as `{code, message, retry_after_seconds, …}`, a page it could not
  read in `failed_results`, a refused key as `Search failed` with the reason only
  in its `detail`.
- **Jina Reader** answers a missing page with HTTP 200, the site's error page and a
  `Warning: Target URL returned error 404` above it, which the script reads as a
  failure. It takes a query string for its own options and decodes the path once,
  so the whole address is quoted into the path. It has no keyless search, so the
  script has it read a search engine's results page: Yahoo's, as HTML, which
  answered every time it was tried, where DuckDuckGo answered with a bot check
  every time. Yahoo needs `fr=fp-tts`, without which it mostly sends its
  temporary-problems page. A page that is neither results nor *did not find
  results* is an error, never an empty answer.

**No failure stops at the first provider.** A refusal, an outage, a timeout, a
body cut short, a changed answer and an empty one all go on to the next, a 403
included: Cloudflare's or a proxy's says nothing about the other four. Results
are never thrown away, though: one with no text is still a link to open, and any
are kept when a retry hint comes beside them. The line on stderr is short and
never the provider's own words for a spent quota, because they are an offer to
sign up, pay per call or answer a survey, and the body tells the agent to take
none. Another error's message is passed on, cut to a line and without the
addresses in it, since a long one filled the line and hid what was wrong with the
page. What Python says of an answer it can't read is reduced to the kind of
error, since the text can quote what was sent, a key included. The five timeouts
add up to less than the two minutes a shell command gets.

**What leaves the machine.** Every query and address reaches a third party, so
the body forbids private ones, and the script refuses to send an address that
isn't public: `localhost`, a private or link-local IP, a name without a dot or
under `.internal`, `.local`, `.test` and their like, or a URL with a password in
it. A key is read from its variable, without the newline one kept in a file often
ends on, which no header can hold. It is sent to its own provider alone, as a
header a redirect doesn't carry, and shown as `[key]` where the provider's
message repeats it. Keenable and Parallel group calls by a session id:
`KEENABLE_SESSION_ID` or `PARALLEL_SESSION_ID` when set, else a new one each run.

**What is printed** has no control characters but tabs and line breaks. A page is
untrusted, and a terminal acts on the escape codes in one: the app takes them out
of a command's output itself, but a person or another agent can run the script
too.

A connected Keenable, Exa, Parallel or Tavily MCP server wins over the script.
The body names none of its tools and tells the model not to look for one: a named
tool sent models through `toolsearch` hunting for a schema the session didn't
have. The shell path must not be used to retry a call the user or a policy
denied.

`search.py` is seeded beside the `SKILL.md`, without the executable bit like every
seeded file, so the body runs it with `python3`, by a path built from the `Base
directory` header since a built-in body cannot use the `${…SKILL_DIR}`
placeholder. It prints UTF-8 whatever the terminal says, because Windows gives a
piped Python its legacy code page. Its unit tests stay in the repository beside it
and are not seeded: the recorded shapes above and no network (`python3 -m unittest
discover -s prompts/skills/web-search -p 'test_*.py'`, run by CI). When a provider
starts failing, `--provider <name>` says how, and a `tools/list` call to its server
prints the current schema.

Loading the skill makes no request; the script goes through the ordinary shell
permission gate. Like the other built-ins its seeded copy is editable, a deleted
file comes back, project skills shadow it, `/skills` disables it, and an
`ALTER_ZERO_SKILLS_DIR` override is never seeded. Smoke Phase 102 checks that the
first launch seeds the script, that it starts, and that a deleted one is restored.

**`jina-reader` is retired.** It taught the agent to read a page through Jina
Reader with curl, which `web-search` does with four other providers ahead of it,
and two skills for one job left the model to choose between them. The next launch
removes an unedited copy, along with `web-search`'s old `scripts/`, and says so
(`docs/extensions/builtin-updates.md`). An edited copy stays, as a skill of the
user's own. What only curl could ask Jina for, a screenshot or the part of a page
a CSS selector names, went with it; whoever needs that can write a skill for it.

#### `yt-dlp`

**`yt-dlp`** downloads media with the external `yt-dlp` CLI: video, audio,
playlists, and subtitles or a transcript. It is **not a YouTube tool**. The
release this was written against has extractors for over a thousand sites
(TikTok, Instagram, X, Reddit, SoundCloud, Bandcamp, Twitch, the Internet
Archive), and a generic one that finds the video in many other pages and takes a
direct file or stream link. The description names some of those sites, since it
is all a model sees before choosing, and the body says to try the URL before
saying a site isn't supported.

The body is one base command, a table of what to add to it, how to look before a
large download, and what to do when it fails. The recipes were run against real
sites, which settled a few of them:

- `-t mp4` goes before any `-S`: a preset's own sort order otherwise replaces a
  resolution cap given first, and the cap is silently lost.
- English subtitles need no `--sub-langs`. `en.*` also matches the tracks YouTube
  translates on request, which it answers with HTTP 429.
- `--no-playlist` is in the base command: a watch link copied from a playlist
  carries the list's id, and without it one link downloads all of it. An option
  given later wins, so the playlist row can turn it back on. It does nothing for
  a playlist's, channel's or podcast feed's own link, which has no one item to
  keep to: a feed of 355 episodes listed all 355 with it. So the body adds `-I 1`
  there unless the user asked for everything.
- MP3 is `-t mp3`, not `-x --audio-format mp3`. The preset takes the MP3 a site
  has, byte for byte, and converts only where there is none. The long form takes
  the site's best audio, often in another format, and converts that.
- The `-t` presets are from 2025. Ubuntu 24.04 packages yt-dlp 2024.04.09, which
  answers `no such option: -t`, so the body names that error as a sign of an old
  version.
- A run can exit 0 and save nothing of use: a video without subtitles leaves no
  file, and a part past the end of one leaves a file of 262 bytes with no length.
  The body has the model check the files, not only the exit status.
- YouTube needs a JavaScript runtime. Deno is the default and Node has to be
  named, with `--js-runtimes node`.
- The install line asks for the `curl-cffi` and `deno` extras. The plain package
  has no JavaScript runtime, and warns on TikTok and Vimeo that it can't pass as
  a browser.

The skill **does not install or bundle** `yt-dlp` or `ffmpeg`, and loading it
downloads nothing. Later CLI calls use the ordinary shell and permission gate.
Browser cookies require asking first, and are never printed or copied. It does
not claim to get past DRM or access controls. Like the other built-ins, its
seeded copy is editable, project skills can shadow it, `/skills` can disable it,
and an `ALTER_ZERO_SKILLS_DIR` override is never seeded.

#### `flaredantic`

**`flaredantic`** guides public localhost shares, webhooks and TCP forwarding
with Flaredantic's external `flare` CLI. Its `SKILL.md` is the four steps, check
what becomes public, start, test, report, and how to stop; `reference.md` under
`prompts/skills/flaredantic/` has the options, each provider's caveats, the
Python API and troubleshooting. Cloudflare is the HTTP default; raw TCP
deliberately uses Serveo (`--tcp` forces it), whose allocated public port may
differ from the local port. Microsoft is an explicit choice: it hosts with
`--allow-anonymous`, so provider login is not visitor authentication, and its CLI
always hosts the same tunnel ID, which may expose other ports. The body sends the
model to the reference before that one, to list the ports first.

The agent checks that the port is the app the user means and that it answers,
then asks before exposing a debug console, admin pages, a file listing, private
data, a database or SSH; HTTPS alone is not app authentication. The tunnel runs in
a tracked background shell, its address is read from its output and never
guessed, and a request to the public address is compared with the local answer
before it is called live: a provider may answer with a page of its own, an error
or a warning to visitors. Stopping it goes through that shell and verifies the
exact wrapper and child have stopped, never a global process kill, which could take another tunnel
down. The check matters: `flare` 0.1.5 handles Ctrl+C and no other signal, so a
plain `kill` of it leaves `cloudflared` running and the address up. A program that
uses the package has the same gap, which the reference's Python example closes.
Nor does `flare` say when a tunnel drops later, since it stops reading its
program's output once it has the address. Microsoft shutdown leaves cloud-side resources; deleting
them needs separate intent.

This is a temporary share from a running machine, not deployment. The skill
adds **no native tool or dependency**, does not bundle or install `flare`, and
loading it executes nothing and starts no tunnel. Later CLI calls use the
ordinary shell permission gate. Its seeded files preserve edits, deleted files
return next launch, project skills take precedence, `/skills` disables it, and
an `ALTER_ZERO_SKILLS_DIR` override receives no built-ins.

#### `alter-zero`

**`alter-zero`** is what the app knows about itself. Ask the agent who makes
it, which version is running, where a setting is kept or how to report a
bug, or mention `$alter-zero`, and its description selects it. Its
`SKILL.md` carries the facts a session must never guess: the maintainer, the
repository, the licence, the Discord, GitHub Sponsors and Ko-fi links,
`/donate`'s addresses, and that the app is the agent, not the model. It has
the model read which copy is running, and so how that copy updates, from the
binary, maps each kind of question to the user guide that answers it, and
says where a vulnerability report and a contribution go. Two files sit
beside it: `reference.md` lists the slash commands, keys, permission modes,
command-line options, files and the environment variables asked about most,
for questions about using the app, and `reporting.md` is how to report a bug
or request a feature, which most sessions never need.

It is a skill rather than more of the system prompt because it is needed
rarely and is long. As a skill, one listing line rides every request and the
body arrives only when a question needs it; a persona holding the same facts
would cost every request of every session, and would be gone under
`--system-prompt`. It is a skill rather than an agent type, as Claude Code's
`claude-code-guide` is, because answering needs no context of its own: the
answer is short, and belongs in the conversation the user is having.

**It answers from the docs, never from memory.** The app is young and
changes every week, so a model's training data knows little of it. A
question its files don't settle sends the model to the guide that covers it:
read from disk in a checkout of this repository, otherwise fetched from
`raw.githubusercontent.com` at the tag of the release `alter-zero --version`
reports, or `main` when no tag names the build. Three pages always come from
`main`: a release's own `CHANGELOG.md` can't list the fix a newer one has,
and a change follows today's `CONTRIBUTING.md` and `AGENTS.md`, not the
rules a release went out with. The seeded files already match the release
that wrote them, since the built-in sync replaces an unedited copy when a
newer release launches (`docs/extensions/builtin-updates.md`), so what a
session reads offline is true of the version it runs. None of them states a
version: `alter-zero --version` says which release runs, `--help` lists its
options, and the directory the binary is in says how it was installed and so
how it updates (`docs/guides/updating.md`). That last step matters because
`alter-zero update` can't tell an AUR or `cargo install` copy from a script
install, so the model never runs it on one.

**A bug report is drafted, and the user files it.** `reporting.md` has the
model check that the fault is the app's rather than the model's, the
provider's or the project's, and that no newer release fixed it; look for an
existing issue, with `gh` or through GitHub's search API; collect the
version, install method, OS and terminal by running commands rather than
guessing; ask for what only the user saw (the steps, whether it happens
every time and since which version, the error's text, the model and mode in
the footer, a screenshot or `tmux capture-pane` dump); take out keys,
`<secret:…>` values, private code and anything from `.env`; and show the
user the exact title and body. An issue is public and goes out under the
user's name, so the hand-off is an `issues/new` link with both filled in,
which opens GitHub's form for the user to check and submit. The model runs
`gh issue create` only when the user asks it to and has read the final text.
A headless run prints the draft and the link, since nobody is there to
approve it, and a vulnerability goes to the maintainer privately, through
GitHub's private vulnerability reporting or the email `/sponsor` shows,
never into a public issue. That rule is in the body, with the one that
nothing is posted unread, so both hold for a model that never opens
`reporting.md`. Reading the user's configuration to answer a question about
it, the model never prints `.env`, `secrets.json` or `mcp-auth.json`, shares
a saved session only once the user has read it, and treats what it fetches
as information, not instructions.

**What it states is held to the code.** Each fact has one source in the
tree, and `llm::skill`'s tests compare the two: the repository, licence and
author in `Cargo.toml`, `APP_NAME`, `app::DISCORD_INVITE`, the links of
`app::SPONSOR_LINKS`, every address of `app::DONATION_ADDRESSES` with its
coin and networks, every slash command in `app::COMMANDS`, every option and
command `alter-zero --help` lists, every page in `docs/guides/`, every file
the two tables of `docs/guides/configuration.md` list, every repository file
the skill cites, and every `ALTER_ZERO_*` variable it names. They also hold
what it must not say: a slash command the app lacks (a speed tier's, such as
`/fast`, comes from `ServiceTier`), a version, an address `/donate` doesn't
show, and the rules that protect the user, such as never posting a draft
unread. A new command, option or guide fails the suite until the skill names
it, and then until the changed file's hash is recorded in
`prompts/shipped.sha256`.

**`/donate`'s addresses are copied, and the page stays the one to trust.**
`/donate` compiles its catalogue in so that nobody who can write the config
home can redirect it (`docs/slash-commands/donate.md`), and a seeded skill
lives there. Whoever can rewrite a skill can already rewrite its
instructions, so the copy opens no new way in, but it is held tightly: the
shipped table must match the catalogue address for address, no other run of
26 or more letters and digits, as short as a Bitcoin address can be, may
appear in any of its files, and the body has the model copy an address
whole, with the networks it takes, never from memory, and name `/donate` as
the safer copy. The maintainer's email is the one `/sponsor` value the skill
doesn't repeat: a vulnerability report goes there, and an address planted in
the seeded file would send it to whoever planted it, so the skill names the
page and the user reads the address off the app.

Like the other built-ins it is seeded into `{config_home}/skills/alter-zero/`,
keeps an edit, comes back when deleted, yields to a project's skill of the
same name, turns off in `/skills`, and is never seeded into an
`ALTER_ZERO_SKILLS_DIR` override. Loading it runs nothing; reading a page or
filing an issue is an ordinary shell call through the permission gate. Smoke
Phase 102 checks that the first launch lists it and seeds its files as
authored, and `llm::skill`'s tests that an edit to it survives a relaunch
and a deleted `reference.md` comes back.

#### `imagegen`

**`imagegen`** is OpenAI Codex's image-generation system skill, ported with its
references and scripts (Apache-2.0, its `LICENSE.txt` seeded beside it). It
drives the native **`imagegen`** tool, which makes images with Images 2.6
(`gpt-image-2.6-sunburst`) through the ChatGPT Codex sign-in, whatever
provider the session runs on (`docs/tools/imagegen.md`). It covers:
- when a bitmap is right and when SVG/CSS is, and that a user who asked for a
  picture gets one;
- that the tool runs on the ChatGPT sign-in and needs no `OPENAI_API_KEY`, which
  the fallback CLI does;
- which way an edit names its images: a path, or `num_last_images_to_include`
  for a picture with no file, never both;
- how to shape a prompt, and Codex's use-case taxonomy;
- where a generated image belongs: copied into the project when the project
  uses it.

Its fallback CLI (`scripts/image_gen.py`, needing `OPENAI_API_KEY` and the
`openai` package) is run through `python3` from the `Base directory` header,
as `web-search`'s script is. Its scripts are Codex's own, unmodified; its
prose is adapted to this app's tool names and paths.

It is the one built-in that is **gated**:
- It is always seeded, so a signed-out launch never retires it.
- Discovery passes over the seeded folder, `{config_home}/skills/imagegen`,
  while the session does not offer the `imagegen` tool
  (`llm::skill::withheld_builtin_skills`). So `/skills`, the `$` picker, the
  listing and the Skill tool all agree that it is not there.
- A `/login` that signs in to ChatGPT turns it on at the next turn's rescan.
- A project's own skill named `imagegen` is never withheld: the gate is the
  folder, not the name.
- A subagent whose type may not call `ImageGen` is not briefed on it.

### The walk re-runs every turn

Discovery runs at startup **and at every turn start** —
`Session::rescan_skills`, right beside the `AGENTS.md` refresh and for the
same reason. A startup-only walk could not notice a skill that had just been
*added*, including one the agent had written for you one turn earlier. The
repeated walk keeps discovery and descriptions current. The tool reads the
body on its first successful load into the agent's context, so edits before
that load are observed; after loading, it reuses the instructions already in
context until that body is removed. Discovery does not reload bodies into
the conversation.

It runs once more when a turn **ends** with nothing queued behind it
(`Session::dispatch_after_turn`). Whoever asked for a skill tries it next, by
name, and a `/name` the menu has not heard of waits in the box as a mistyped
command does (`docs/input/slash-skills.md`). A headless run has no composer
and skips it.

The cost is three `read_dir`s per directory from the cwd up to the project
root, plus three personal ones (six at a repo root, nearly all `NotFound`),
and one small read per skill, beside a turn's network requests. Two things
follow from the new set beyond the registry itself, and both matter:

- **The listing is re-rendered**, so this turn's context carries it. A
  listing that *changed* does invalidate the prompt cache behind it — but a
  listing that changed is one where the answer genuinely differs, and an
  unchanged listing renders byte-identically, so the steady state is
  unaffected.
- **The backend is rebuilt only when the tool set changes.** The `skill` spec
  is decided at `with_skills` time, so the *first* skill appearing (or the
  last one going away) has to re-attach; `ModelSession::refresh_skills`
  compares its recorded `skills_attached` against the live verdict and does
  nothing on the turns — nearly all of them — where the answer is the same.
  Rebuilding unconditionally would re-derive the whole backend every turn for
  nothing.

The `/settings` **Skills** row's availability is re-derived too, since "did
anything load" can now flip mid-session.

Discovery never fails a session: an unreadable root is skipped, and a
`SKILL.md` that won't parse is collected as a [`SkillError`] and surfaced as a
one-row toast naming the file and the reason
(`Skill /p/.claude/skills/broken/SKILL.md: missing YAML frontmatter delimited
by ---`, `(+N more)` when there are others), never a panic and never
silence — going quiet is what makes "my skill isn't being used" unanswerable.
Because the walk now repeats, so would the toast: [`unreported_errors`] keeps
it to **once per file**, and the reported set is re-seeded from each walk, so
a file that is fixed and broken again reports again.

## The listing

Every turn, the derived context leads with one `<system-reminder>` whose
sections are the project doc (AGENTS.md, `docs/context/project-doc.md`), then the
skill listing, then the subagent types the `Agent` tool can launch
(`docs/agents/subagents.md`; any section may be absent — the wrapper is
`reminder::reminder_message`, the skills section is `skills::skill_section`,
and `skills::listing_message` is that section wrapped alone, which is what a
launched subagent gets):

```
<system-reminder>
Use the following contexts and instructions:

Codebase and user instructions are shown below. Be sure to adhere to these instructions. IMPORTANT: …

Contents of /work/my-app/AGENTS.md (project instructions, checked into the codebase):

…

The following skills are available for use with the Skill tool:

- commit: Create a git commit with staged changes
- dataviz: Use when creating any chart, graph, plot or dashboard…

Available agent types for the Agent tool:

- general-purpose: General-purpose agent for researching complex questions… (Tools: *)
- explore: Read-only search agent for broad fan-out searches… (Tools: Bash, Read, Skill, mcp__*)
</system-reminder>
```

It is a **leading fragment**, not history: the two listing sections are
rendered at the boundary into `App::listings` (`subagents::listing_sections`)
and `context::context_messages_full` wraps them, behind the instructions
section, into the one block in front of the conversation — so Ctrl+D shows
it, `App::estimate_context_tokens` counts it, and it survives a `/compact` at
the front exactly like the project doc. It never enters `history`, so it
cannot be backtracked past or recorded twice.

Its position is *after* the AGENTS.md section and before everything else,
which is a prompt-cache decision: every section is re-rendered per turn, and
one that moves invalidates every token behind it.

The listing is budgeted like the reference's `formatCommandsWithinBudget`:
each entry's description is capped at [`MAX_LISTING_DESC_CHARS`] (250), and if
the whole listing still exceeds [`listing_budget`] — 1% of the model's context
window, in characters, the reference's `SKILL_BUDGET_CONTEXT_PERCENT` — the
descriptions are trimmed to an even share, degrading to names-only rather than
dropping skills. A skill you can't see is a skill you can't invoke; a skill
with a short description is merely a worse match.

A skill that only the user may start is not listed
(`SkillRegistry::offered`): the model is not told of what it may not call.

What MCP servers offer follows in a section of its own
(`skills::served_skill_section`), its rows within a budget of the same size, under
a line saying that they are the servers' words, not the user's and not this
machine's.

## The tool

Offered as `skill` (lowercase on the wire like every other tool here,
displayed as `Skill`) **only when at least one skill loaded** — with none the
tool has nothing to do, and both references omit it too. It is offered even
when every one of them is the user's to start, since the call the app makes
for `/name` (`docs/input/slash-skills.md`) needs it in the request.

```json
{"name": "dataviz"}
```

`name` is the whole schema. The reference's optional `args` string is
**deliberately absent** — see [Why there are no arguments](#why-there-are-no-arguments)
below.

**The parameter is `name`.** It was `skill`, Claude Code's spelling, and Codex
models kept getting their first call wrong: they sent `name` and spent a round
on ``missing field `skill` ``. `name` is also what the skill is called
everywhere else the model meets it, in the listing and in a `SKILL.md`'s
frontmatter, and what OpenCode's `skill` tool documents. The old key still
parses (a serde alias on `SkillArgs`, and the same fallback in
`tools::summarize_call` for the header), so a resumed conversation's calls and
a model trained on Claude Code's tool are not refused; only the schema stopped
offering it. A lifecycle hook sees the arguments as the model sent them, so
one that reads the skill from `tool_input` should take `.tool_input.name //
.tool_input.skill`.

The body the model receives is prefixed with its own directory so relative
references resolve, and closes on one line saying the skill is loaded
([below](#load-once-while-the-instructions-remain-in-context)):

```
Base directory for this skill: /home/u/.claude/skills/dataviz

# Data visualization
…

Skill dataviz is now loaded and stays in context. Follow the instructions above; do not load it again.
```

`${ALTER_ZERO_SKILL_DIR}` / `${CLAUDE_SKILL_DIR}` in the body expand to that
same directory (the second spelling for ecosystem compatibility). That
expansion is the **only** rewrite the loader performs: between the header
line above it and the closing line below it, a body reaches the model
exactly as its author wrote it.

### Load once while the instructions remain in context

The tool description briefly tells the model when to load a skill, says that a
message opening with `/<name>` or mentioning `$<name>` asks for one, points to
the `<system-reminder>` for valid names, and says to load each skill only once
while its instructions remain in context.

The result says it too, where the model reads the instructions. A first load
closes on one line (`skills::loaded_skill_result`, which the offline demo
calls as well):

```text
Skill dataviz is now loaded and stays in context. Follow the instructions above; do not load it again.
```

With the description alone, nothing in the result said the skill was now
loaded. Measured against Google Antigravity, over two turns in one
conversation — a `$changelog-entry` task, then `-c` with a second request of
the same kind — `gemini-3-flash` called the tool again on the second turn in
7 of 20 runs without the line and in none of 20 with it; every run, either
way, still finished the task. The line goes **after** the body: the
directory header must stay first, since it is how `LoadedSkills` (below)
recognises a load, in results recorded before the line existed too. It also
goes after the byte cap, so a truncated body still ends on it.

The executor enforces the rule as well: a repeated call succeeds with only:

```text
Skill dataviz is already loaded. Follow its instructions; do not load it again.
```

It neither rereads `SKILL.md` nor appends its body again. This saves the body
tokens even when a model ignores both. The normal name and enabled
skill checks still run first, and a failed read or parse does not mark a skill
as loaded, so a repaired file can be retried.

`LoadedSkills` belongs to one agent's running turn. It is seeded from that
agent's incoming messages, pairing assistant `skill` call IDs with tool
results containing a rendered body and matching its directory header to the
current registry. Matching accepts raw and secret-redacted headers, so normal
result masking cannot bypass deduplication. A user quoting a skill, a failed
call, or an already-loaded reminder does not establish a load. Directory
identity keeps aliases and hook rewrites from causing a second body load.
Successful loads update the set
immediately, covering repeats within one batch and later rounds.

Rebuilding this set from the actual context also covers later turns, resumed
sessions, backend rebuilds, and subagent continuations without a separate
persistent cache. Each subagent uses its own messages, so a lead's load cannot
suppress the subagent's first load. If compaction, `/clear`, or backtracking
removes the body, the skill can be loaded again. A process-wide or
session-lifetime cache would incorrectly block that recovery; prompt guidance
alone would still allow duplicate bodies.

If a secret is renamed, removed, or changed after masking a directory header,
that older header may no longer identify the skill. A fresh load is then
allowed rather than suppressing a different skill on uncertain evidence;
subsequent calls recognize the new result normally.

### Why there are no arguments

The reference's schema carries an optional `args` string, substituted into the
body for `$ARGUMENTS` and for `$1`…`$9` split on whitespace, with a trailing
`Arguments: {args}` line appended when the body named no placeholder. All of
it is gone. Three things were wrong with it:

- **It rewrote the body's own prose.** The substitution pass ran over the
  whole text — prose, code fences, examples alike — so a skill could not
  *document* the tokens it was written to use. That is not a hypothetical: the
  built-in `skill-creator` had to be split into two files over it, because a
  live run read `` `create commit-style` `` where its `SKILL.md` said
  `$ARGUMENTS`. A body that means `$ARGUMENTS` literally now says so.
- **Nothing needed it.** What a user types after `/name`
  (`docs/input/slash-skills.md`) or around a `$name`
  (`docs/input/skill-mentions.md`) is already in their message, beside the
  body. That left the field for the model to fill in freehand — an invented
  value, substituted into instructions the user wrote, with no user in the
  loop to see it happen.
- **It cost a decision on every call.** A parameter in the schema is one the
  model weighs and fills; the tokens are spent whether or not the skill has
  any use for them.

What a skill needs to vary per run belongs in its body — *ask the user which
branch to review* — where the instruction is visible, rather than in a
parameter the model quietly guesses at.

A call recorded before the change still replays cleanly: the executor's
`SkillArgs` ignores unknown fields (serde's default), so an old rollout's
`{"skill": "x", "args": "y"}` loads `x` and drops the rest.

### Why the result is a two-text split

`ToolOutcome::context` already exists for exactly this shape — "the cell shows
one thing, the model reads another" — built for `AskUserQuestion`
(`docs/tools/ask.md`). A skill call reuses it wholesale rather than growing a
parallel mechanism:

- `output` = `Successfully loaded skill` → the committed cell's `⎿` row;
- `context` = the whole rendered body and its closing line → what the tool
  call returns to the model.

Everything downstream is inherited and needs no new code: the green
`StreamEvent::ToolAnswered` path, `ToolCall::context_output` recording,
`context::context_messages` replaying the body as the `tool` result on every
later turn, the rollout round-trip so a `/resume` restores it, and Ctrl+D
showing what was actually sent. The reference achieves the same thing by
injecting a separate user message after the tool result; we don't need one,
because a `tool`-role result is already a place a long text can live here.

**Ctrl+O keeps the one line too.** The transcript is the record of what
happened; Ctrl+D is the record of what was *sent*. That is already the rule for
every other two-text call here — a permission-rejected `write` expands to its
red `User rejected …` display, never the stop-and-wait text the model read —
and it is the reference's behaviour as well. It also keeps a 100 KiB skill body
out of the transcript render cache, which is rebuilt per commit.

A call recorded without its raw arguments replays as `{"name": "<name>"}`:
history stores the one-line summary, and for this tool the summary *is* the
name. Since `name` is now the whole schema, that replay is **exact** — nothing
is lost — where it used to be lossy for the optional `args` (a provider that
validates the schema rejects the `skill({})` an unmapped tool would have
replayed, which is why the reconstruction exists at all).

The body is capped at [`SKILL_BODY_MAX_BYTES`] (100 KiB — the reference's
`maxResultSizeChars`), truncated with a marker rather than refused. The
closing line is added after the cap, so a truncated body still ends on it.

A call naming an unknown skill resolves **red and recoverable** with the
available names listed, so the model can correct itself in the same turn
rather than ending the round on an error.

### What it deliberately does not do

The reference's `context: fork` (run the skill in a subagent), `allowed-tools`
(widen the permission set for the skill's duration), `model:`/`effort:`
overrides, hooks-in-frontmatter, and `!`-shell interpolation in the body are
all **parsed-and-ignored**. Each is a permission or a control-flow decision
wearing a markdown file's clothes, and this TUI already has explicit,
user-visible seams for all of them (`/settings`, Shift+Tab, `docs/tools/permissions.md`,
`docs/agents/agent-tool.md`). A skill here is *text*, and text cannot escalate.

That is also why a skill invocation raises **no permission prompt**: nothing
runs. The body it loads is subject to every gate it then tries to pass
through — a skill telling the model to run `rm -rf` still meets the permission
modal at the `bash` call. An MCP server's skill is the exception: the text of a
skill here was put there by the user, and that one is a server's
(`docs/extensions/mcp-skills.md` *Who is asked, and when*).

## `/name` and `$name`

A user asks for a skill in one of two ways, and both end in a call of this
tool, so there is one implementation of a load rather than three.

**`/name` at the start of a message runs the skill.** The app makes the call
before the model reads anything, and a skill that can't be loaded ends the
turn there, so the model never answers such a message without the instructions
(`docs/input/slash-skills.md`). The `/` palette lists every skill the user may
start, under the built-in commands.

**`$name` anywhere in a message mentions it**, and the model makes the call.
The **Skill tool's own description** tells the model a `$<name>` mention is a
request to run that skill, and the listing tells it which names exist. The
rest of the line needs no parameter to carry it: it is already in the user's
message, right there in the same context as the body the call loads. (The
guidance lives on the tool because it rides every request the tool does — the
retired `prompts/tools.md` note and the listing's old closing sentence each
said it a second time, per turn.) Verified end to end against a live model:

```
❯ $haiku-writer about tmux
● Skill(haiku-writer)
  ⎿  Successfully loaded skill
● Grid of terminals, …
```

The composer's **`$` skill-mention picker** (`docs/input/skill-mentions.md`)
feeds the same rails: typing `$` anywhere in a message fuzzy-completes the
discovered skills' names and Tab/Enter insert the `$<name>` mention.

## Turning one skill off: the `/skills` menu

`/skills` replaces the composer with a searchable list of the skills discovered
for the current directory, and of those the connected MCP servers offer. Typing or
pasting filters names and descriptions. Up
and Down move the selection. Enter or Space toggles the selected skill
immediately and keeps the menu open. Esc clears a search and closes the menu
when the field is empty. The footer shows the actions available with the current
results.

The whole page shows up to five skills. A `→` marks the selection, and the
counter below the names gives its position among the search results. The
header counts the whole catalog, so filtering down to one match still shows
how many skills are enabled overall. `SkillsMenu::enabled_count` counts only
discovered skills, since the saved disabled set can include skills installed
on another machine. A catalog with no skills shows `0 skills` and lists the
paths where a `<name>/SKILL.md` can go.

Each row shows the skill's name and state (`✔ enabled` or `◯ disabled`).
When space is tight, the state mark alone leaves more columns for the name.
The preview is titled with what a message says to use the highlighted skill,
over its wrapped description: `/web-search`, or `$name` for a skill that
`/name` does not run (`docs/input/slash-skills.md`). With room for two
columns, the preview sits beside the list. The column widths are based on the
catalog so the preview stays in place as the user navigates or filters. In a
narrow window the preview sits below the counter.

```text
  Skills
  2 skills · 1 enabled

  ❯ Search by name or description

  → commit-helper   ✔ enabled     /commit-helper
    dataviz         ◯ disabled    Write a commit message in house style
    (1/2)

  ↑↓ move · Space/Enter toggle · Esc close
```

If the session's **Skills** switch is off and skills are installed, the
header points to `/settings` to turn it on. The per-skill choices can still
be changed and saved. A search with no matches keeps the query visible and
offers Esc to clear it.

The page is one builder, `model_view::StatusListPage`: names, a status column
and the highlighted row described beside or below them. `/login`'s lists and
`/logout` build theirs with it too (`docs/llm/llm.md`), so a change to the
look or to how it sheds reaches all of them.

### A terminal too short for the page

`skills_view_lines` builds the page for the available height
(`StatusListPage::lines`). Beside the
list, a long preview can use the rows the list already occupies. If the
full description would push the list off screen, an ellipsis marks where
the preview ends. In the stacked layout the description can shrink to a
single line. On a shorter terminal the preview and counter yield to the
compact picker. It keeps the search field, up to three skill rows and the
key hint, with reserved rows for the counts above and below the visible
window. The header stays while it fits, including the session-off note
when applicable.

At smaller heights the shared compact layout gives up its overflow rows,
rules, list rows and hint in steps. Two rows suffice for the query and
highlighted skill. A single row keeps the search field. The caret follows
the prompt in the built page, including when the session-off note wraps or
the header gives way. The same page builder supplies the height, paint
and cursor position. The shared rules are in
`docs/architecture/view-flow.md` under *Below the compact page*.

### What a toggle changes

Disabling has to hold in **three** places, and does:

- the skill leaves the `<system-reminder>` listing, so the model never chooses
  it;
- it leaves the `/` and `$` menus, and a message that opens with its `/name`
  is only text;
- `SkillRegistry::find` refuses it, so a model that remembers the name from an
  earlier turn gets the recoverable "unknown skill" error instead of loading
  something the user turned off.

`SkillRegistry::snapshot` still returns it — the menu must show a disabled
skill, or you could never turn it back on. That is why the registry answers
two different questions: `is_empty` ("was anything **found**?", the
`/settings` row's availability) and `has_enabled` ("is anything **on**?",
whether the `skill` tool is offered at all). Turning every skill off withdraws
the tool exactly as having none installed does — the same rule, since a tool
that can only answer "unknown skill" is worse than no tool. That withdrawal is
also why a toggle rebuilds the backend: the registry handle is shared, so the
executor and the listing see the change immediately, but the **tool set** is
decided when `with_skills` runs.

### Where it persists

`{config_home}/skills.json`, `permissions.json`'s shape exactly:

```json
{ "projects": { "/abs/cwd": { "disabled": ["haiku-writer"] } } }
```

Per **project**, because skill relevance is project-specific: a `dataviz`
skill earns its listing tokens in an analytics repo and not in a kernel
driver. The session-wide switch already exists as the `/settings` **Skills**
row, so this file is the finer scope rather than a second copy of the same
decision. Writes are a read-modify-write (another project's entry written
meanwhile survives) and best-effort (a read-only home never kills the TUI); an
empty set **drops** the project's entry, so re-enabling the last skill leaves
no residue and the file stays a diff from "everything on".

A disabled name that isn't installed here is **kept** rather than pruned: the
same file serves a checkout on another machine where that skill does exist,
and pruning on load would silently re-enable it there.

### Verified end to end

Against a live model, with three skills on disk:

| step | observed |
|---|---|
| disable `haiku-writer`, ask for a haiku | no `Skill(…)` cell, and the reply **lost the `— alter-zero` signature** the skill body mandates — the body never reached the model |
| Ctrl+D | the `<system-reminder>` lists the other two only |
| force `skill(haiku-writer)` while others are on | red `⎿ Unknown skill: haiku-writer. Available skills: commit-helper.` — recoverable, and the "available" list excludes every disabled one |
| disable **all** | no listing at all, and the tool is withdrawn (`⎿ unknown tool: skill`) |
| restart | the menu opens with the same skills off |
| re-enable | the skill loads again and the signature is back |

The built-in `skill-creator` has its own two live runs (`tests/live_openrouter.rs`,
on the `a0_venice` key):

| test | observed |
|---|---|
| `live_the_built_in_skill_creator_writes_a_skill_this_crate_can_load` | the prompt never names the skill — the **description alone** earns the load — and the `commit-style/SKILL.md` the model then writes is one this crate's own walk discovers and parser accepts |
| `live_the_skill_creator_sends_the_model_to_its_reference_file` | asked for a skill that takes an argument, the model follows the body's pointer, `Read`s `reference.md`, and writes a body using a live `$1` — the indirection works on a real model, not just on paper |

The second is the one worth keeping: the reference file only earns its
existence if a model actually opens it.

The signature is the useful probe: it is *in the skill body and nowhere else*,
so its presence proves the body reached the model and its absence proves it
didn't — better evidence than the cell, which only shows what the TUI drew.

## Settings

`/settings` gains a **Skills** row (`SettingKey::Skills`): on by default,
`off` drops the tool and the listing at the next turn — the row reads
`unavailable` when no skill loaded, since there is nothing to turn on.
`ALTER_ZERO_SKILLS=0` seeds it off for the session. It is the session-wide
switch; `/skills` is the per-skill one.

`/settings` → **Tools** = `off` withdraws the whole tool set, `skill`
included — so it withdraws the listing too. That is
`SessionSettings::skills_offered`, the one gate the listing and the tool set
share, and it is deliberately *not* `skills_active`: the **Skills** row keeps
its own value (Tools must not rewrite it), while what reaches the wire is the
conjunction. Gating the listing on the Skills row alone left a
`<system-reminder>` naming a `skill` tool the request never carried — a dead
end the model spends a round hunting for. That is one invariant with three
enforcement points, and this is the third: the rescan's conditional rebuild
keeps the tool set current, `skills_offered` keeps the listing and the tool
set on one gate, and `subagent_skill_reminder` (below) carries the pair onto
the subagent surface. The `/compact` summarization turn runs on the
tools-free backend and so carries no listing either.

Because a `skill` call goes through the ordinary tool loop, it also meets the
lifecycle hooks: `PreToolUse` can block or rewrite one, `PostToolUse` sees the
load. Claude Code's spelling is aliased, so `{"matcher": "Skill"}` selects it
here unchanged (`hooks::claude_code_alias`, `docs/extensions/hooks.md`).

## Module layout

| Where | What |
|---|---|
| `src/skills.rs` | **pure**: `SkillMetadata`, frontmatter parse, who may start a skill (`SkillInvocation`), name validation, listing + budget, body render and its load-once closing line, the `SkillRegistry` handle |
| `prompts/skills/` | embedded and seeded built-ins: `skill-creator` and `flaredantic` (`SKILL.md` + `reference.md` each), `alter-zero` (those and `reporting.md`), `web-search` (`SKILL.md` + `search.py`, its unit tests beside it unseeded), `imagegen` (`SKILL.md`, `LICENSE.txt`, four `references/*.md`, two `scripts/*.py`), `yt-dlp` (one `SKILL.md`) |
| `src/llm/skill.rs` | root resolution, the `read_dir` walk, the built-in sync (`sync_builtin_skills`, over `crate::builtins` — `docs/extensions/builtin-updates.md`), context-derived `LoadedSkills`, the tool executor (`run_skill_tool`), and the calls the app makes for a `/name` (`SkillStarter`, `SkillStarts`) |
| `src/llm/tools.rs` | `skill_spec()`, `display_name`, `summarize_call` |
| `src/llm/backend.rs` | `with_skills` — the `with_tasks` pattern |
| `src/context.rs` | the leading listing fragment |
| `src/tui/bootstrap.rs` | the built-in sync, then discovery at startup, and the failure toast |
| `src/tui/models.rs` | `with_skills` on every backend rebuild, `sync_skill_listing` |
| `src/app/skills_menu.rs` | the `/skills` picker's state, rows and key map |
| `src/ui/skills_view.rs` | the `/skills` picker's rendering and geometry |
| `src/tui/settings.rs` | opening the menu, and applying a toggle |

Subagents carry the tool too (`SubagentConfig::skills`): a side agent benefits
from an authored `SKILL.md` exactly as the lead does, and loading one is pure
text, so it needs no gate of its own.

They carry the **listing** with it — `subagent_skill_reminder`, pushed onto
the agent's message list right after its launch prompt and ahead of any
`SubagentStart` hook note, so it reads as part of the briefing. A subagent
starts on a fresh context, so the lead's `<system-reminder>` never reaches it;
with the spec but no roster it would have to guess a name and read the real
ones back out of the "unknown skill" error, and the spec's own description
would be lying to it ("the available skills are listed in a system-reminder
message in the conversation"). This is the same invariant `skills_offered`
enforces for the lead, applied to the other surface: the tool and the listing
travel together, or neither does. Its budget is the default 8 000 characters —
`SubagentConfig` carries no context window, and a roster is small.

The offline `DummyAi` carries a `skills` scenario (cue `skill`) whose cell and
context entry are built by [`SKILL_LOADED_DISPLAY`], [`render_skill_body`] and
[`loaded_skill_result`] — the very constants and formatters `run_skill_tool`
uses — so the offline demo is byte-for-byte the live one, the rule every
scripted demo follows. `smoke.sh`
Phase 76 drives it, and gets its hermetic (skill-free) session for every other
phase from `ALTER_ZERO_SKILLS_DIR` pointed at an empty temp dir.
