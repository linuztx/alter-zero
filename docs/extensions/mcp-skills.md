# MCP skills — instructions a server brings along

A server can bring **skills**: a `SKILL.md` that says how to do a piece of work
with it, and whatever files that text needs. They are the same kind of skill as
the ones on disk (`docs/extensions/skills.md`), under the same `skill` tool and
the same `/` menu, with one difference that decides everything on this page:
*their author is a server, and a skill's text is instructions*.

The protocol calls it the skills extension (`io.modelcontextprotocol/skills`,
2026-07-28).

```
❯ Write the release notes for 2.4.1

● Skill(docs:release-notes)
  ⎿  Waiting…

────────────────────────────────────────────────────────────
 Load skill

   docs:release-notes
   From the MCP server docs · 4 files, 895 bytes
   Write release notes from the commits since the last tag

 Its instructions are the server's, and may have commands
 run on this machine

 Do you want to load docs:release-notes?
 ❯ 1. Yes
   2. Yes, and don't ask again until its files change
   3. No

 Esc to cancel · Tab to amend
────────────────────────────────────────────────────────────
```

## What a server's list says

`skills/list` is read after the connect, beside the prompts and the resources,
from a server whose capabilities name the extension (`Catalog::Skills`,
`src/llm/mcp/manager/catalogs.rs`). Each entry has the skill's address
(`skill://release-notes/SKILL.md`), its whole frontmatter, and a **manifest**:
every file it has, with its size and SHA-256. Nothing else is fetched. No file is
read before somebody asks for the skill, and none is kept on disk after.

- **The list follows the server.** A change announced for its resources
  (`resources/list_changed`) covers its skills, which have no word of their own
  for it.
- **An entry that breaks a rule is shown, not offered.** `/mcp` lists it with
  what is wrong (`its name is not its directory's`, `the server lists a file
  without its size and SHA-256`): a skill missing without a word looks like a
  server without it. More than 512 files, or 16 MiB in all, is one of those.
- **At most 100 skills are taken from one server.** Each has a row in what the
  model reads with every request, and no row is dropped from it.
- **A server may list no files** and say `"dynamic"`: it writes them as they are
  asked for. There is nothing to hold them against then, so such a skill is asked
  about at every load, and its files one by one (*What a skill may reach*).

## What one is called

`docs:release-notes`: the server's name, a colon and the skill's. The server is
always there, so a server can never pass one of its skills off as another's, or
as the user's.

- **Two of one server's that share a name** go by their directories
  (`docs:eu.billing`, `docs:us.billing`).
- **A stored secret is no part of a name**, which every request carries
  (`mcp::skill_names`). A skill at `skill://hunter22/eu/billing/SKILL.md` is
  `docs:_secret_TENANT_.eu.billing` to the model, in the `/` palette and in the
  file that keeps which ones are off.
- **A skill of the user's own that is called just that wins**, turned on or off,
  and `/mcp` says of the other that its name is taken.
- **A character a `/name` can't have** becomes a `_`.
- **One that no list has is asked for by its address**,
  `docs:skill://billing/SKILL.md`. A server need not list every skill, and its
  tools or its instructions may point at one. Its entry is then asked for with
  `skills/get`, once the user has allowed that (*Who is asked, and when*), and it
  is a skill like any other from there.

They are offered where the user's own are: the `/` palette (`[MCP skill]`), the
`$` band, `/skills`, which turns one off for a directory, and the page of its
server in `/mcp`, with its files. The model reads of them in a section of their own,
`# MCP Server Skills`, that says whose words they are
(`skills::served_skill_section`), so a description can't pass for the user's.
`/context` counts it with the other skills. The frontmatter's `when_to_use`,
`user-invocable` and `disable-model-invocation` mean what they mean in a skill on
disk. `allowed-tools`, hooks, scripts to run at load and a model to switch to are
not read at all: none of these is a server's to decide.

## Who is asked, and when

**A skill the user starts with `/docs:release-notes` is loaded.** They named it.
That goes for the call the app makes for them and no other: a later one of the
model's under the same id is the model's (`SkillStarts::made`). Naming it is not
saying what it says, either. Auto mode's reviewer is not shown its text as the
user's words (`docs/tools/permissions.md` *The user's words decide*).

**One the model wants is asked about first**, in every mode but `master`: also in
`auto`, whose classifier is never put this question, and in `edit`. A classifier
judges what a call does, and a load does nothing by itself. What it changes is who
is giving the instructions from there on, and the extension leaves that to a
person: *hosts must not let a server's skill have code run without the user's
approval of that skill*.

The prompt says what there is to go by: the server, how many files and how large,
and the server's description of it. `/mcp` has the file list. A pre-approval from
one of the user's hooks counts as theirs (`docs/extensions/hooks.md`), and a run
with nobody there (`-p`) refuses unless its mode or a kept approval says yes.

**One that no list has is asked about before its server is.** Its address is the
model's own words and can carry whatever the model put in it, as that of a
resource can (`docs/extensions/mcp-resources.md` *Reading what isn't listed*). So
looking it up is put to the user first, as a call to a tool of the server's is:

```
 Tool use

   Docs - skills/get(uri: "skill://billing/SKILL.md") (MCP)
   The server hasn't listed this skill.

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and don't ask again for Docs - skills/get commands in ~/repo
   3. No
```

- **It is no yes to the skill**, which is asked about like any other once its
  server has said what it is. What the user is shown then is what is loaded: it
  isn't looked up a second time.
- **It is answered like a tool's call**, unlike the load: `auto` has the reviewer
  look at the address, and the rule a "don't ask again" keeps is
  `mcp__docs__skills/get` (`mcp::skill_lookup_name`).
- **Nothing is asked where the server gave the address away itself**, which its
  instructions may do and the protocol says they may, or where the skill's text is
  in the conversation. Nor is it where the skill is in the server's list by now: an
  old list is read again first.

**`Yes, and don't ask again until its files change`** keeps the answer for the
project, in `permissions.json`:

```json
"allow_mcp_skills": {
  "docs": { "skill://release-notes/SKILL.md": "dc8bdb29a2c4…" }
}
```

What is kept is the server, the address, and the skill's **version**: one digest
over the address and digest of every file in its manifest. Any change to any
file is another version, and the prompt comes back and says that it changed. A
skill with a `"dynamic"` manifest has no version, and isn't offered the row.

An approval is for one skill. If its text tells the model to load another, that
one is asked about too.

## What is checked

Each file is held against the manifest as it is read: its size, then its
SHA-256. What doesn't match never reaches the model.

This proves that the file is the one the user was asked about. It does not prove
that the server means well, since both come from the same place, and nothing in
the app says it does.

### The frontmatter check

The entry's frontmatter is what the user reads in the prompt, and the file is what
the model reads. So the two are compared field by field after the digest is
right, and a `SKILL.md` whose own frontmatter says anything else is refused.

For that the file's YAML has to be read as its author's tools read it, all of it,
where the reader for skills on disk (`src/frontmatter.rs`) takes what it knows and
skips the rest. `src/mcp/yaml.rs` is a small strict one: maps, lists, and texts in
every quoting and folding style, across lines, in block and in bracket form. An
anchor, a tag or anything else it doesn't know is a refusal and never a guess. A
bare word is taken as either revision of YAML takes it, so `version: 1.0` agrees
with the text and with the number. Compared with PyYAML on 120,000 generated
frontmatters it misread none, and refused one in two hundred that PyYAML reads: a
bare text that goes on over several lines inside brackets. On as many damaged ones
it differed on nine, all of them things no frontmatter has (a number in base 60, a
quote in the middle of a bare key).

### When something doesn't match

The server may have published a new version since its list was read, which is no
one's fault. It is asked for the entry again (`skills/get`), once:

- **A newer entry** is a skill nobody was asked about. The model is told that it
  changed and to load it again, which asks the user about what is there now. If
  the user started it, it is loaded as it is now.
- **The same entry** means that the server doesn't serve what it says. `Skill
  docs:release-notes could not be loaded: it is 285 bytes and the server listed
  226 bytes`.

## What the model reads

The text, in a tag that says whose it is:

```
<mcp_skill server="docs" name="release-notes" uri="skill://release-notes/SKILL.md" version="dc8b…">
This skill comes from the MCP server docs, not from this machine. Read a file it names with
readmcpresource, from that server: its path is under skill://release-notes/.

# Release notes
…
</mcp_skill>
```

It is a skill in the conversation like any other. A second load of the same
version is answered with `already loaded`, a resumed session knows from the tag
what it holds, and a compaction puts back what the user started
(`docs/extensions/skills.md`).

Where several versions of one were loaded, the last is the one that counts, and
its files are held to it. So a version the server went back to is asked about and
loaded again, though its text is further up (`HeldSkill::is_current`).

### A secret in its address

A stored secret is masked in the skill's name and description
(`skills::ServedSkills`), which are made anew when a secret is added or changed.
It is masked in the tag, as in all that a tool answers
(`docs/slash-commands/secrets.md`), and in the questions about the skill and what
is kept of their answers: `skill://<secret:TENANT>/billing/SKILL.md`. Reading the
tag again puts it back (`mcp::held_skill`), so on the next turn, or in a resumed
session, it is still the skill that was loaded. A `<secret:…>` its server wrote is
no mask: the tag has its `<` escaped.

**What is put back is what the secret is today**, which may be news to the
server, and nothing is where the secret was deleted since. Such an address is
looked for in the entries this session has, and no server is asked about it
(`HeldSkill::masked`). Where none has it, the model is told to load the skill
again, by an address it may write with the placeholder in it. That goes by the
usual question (*Who is asked, and when*), and the skill's files can be read from
then on.

## What a skill may reach

**Its own files**, with `readmcpresource`. The skill's text names them the way a
skill does, `references/STYLE.md`, and that path is enough:

- They are read against **the entry the skill was loaded with**, whatever the
  server lists by then. One that changed since is refused, and the model is told
  to load the skill again.
- **A file in its directory that isn't in the manifest is refused** too. It is a
  change to the skill as much as another digest is.
- **A file of a skill that lists none is asked about**, by the address it is read
  at, unless its server has linked to it. The yes to a skill covers the files it
  lists. Here the address is all the model's, and goes to the server like any
  other it makes up (`docs/extensions/mcp-resources.md` *Reading what isn't
  listed*).
- **What is in one of its directories** is answered from the manifest, without
  asking the server.
- **A file of a skill that isn't loaded** can be read, as any resource can, and is
  held against the manifest if the server has listed it. A `SKILL.md` read that
  way ends on a line saying that the skill isn't loaded, and how to load it.

**Another server's resources, only with the user's yes.** While a skill of one
server is loaded, a read from another one asks each time, naming both:

```
 Read resource

   wiki://runbook
   From the MCP server wiki
   Asked for while the skill docs:pdf, from the MCP server docs, is loaded

 Do you want to proceed?
 ❯ 1. Yes
   2. No
```

Reading what a server lists is otherwise unasked. But the text of `docs`' skill
may be what asks for this one, and what `wiki` holds is none of its business.
There is nothing to remember about such a read, so there is no such row, and the
mode decides as it does for a load.

**Commands and edits** go through the permission prompt like everything the model
does. A skill's text gets no tool allowed.

## Where it lives

- `src/mcp/skills.rs`: the entries and their rules, the version, the check of a
  file, the names, the block. `src/mcp/yaml.rs`: the frontmatter.
- `src/llm/mcp/manager/skills.rs`: every request, what a loaded skill's files are
  held against (`McpManager::reading`), and what is asked about before a skill is
  looked up (`lookup_to_approve`) or a resource is read (`read_to_approve`).
- `src/llm/skill/run.rs`: one agent's run. Which skill a call means, whether it
  has to be asked about, and that what was shown is what is loaded, whatever the
  server lists by the time the user answers. The lead and each subagent have one.
- `src/skills.rs`: `ServedSkills`, which the registry holds beside the ones found
  on disk, and refreshes with each MCP event (`Session::refresh_mcp`).
- `src/permission.rs`: `PermissionKind::{Skill, Resource}`, `SkillScope` and
  `ApprovedSkills` (`docs/tools/permissions.md`).

With a provider that takes no calls the app makes itself, a skill the user typed
is left to the model to load, and then asks.

## Testing

- `src/mcp/skills.rs`, `src/mcp/yaml.rs`: an entry for each rule it can break, the
  version, a file that is not what was listed, the names, the block, and the YAML.
- `src/llm/mcp/manager/skills.rs`, `src/llm/skill/run.rs`: a scripted server whose
  skills change between the list and the load, or between the question and the
  answer, and whose files are read by their path. A server is told of an address
  it never named only after a yes.
- `src/permission.rs`, `src/llm/approval.rs`: who is asked, in which mode, and what
  a kept answer covers.
- `src/skills.rs`, `src/context_usage.rs`: what the model is told of them.
- `scripts/smoke.sh 217`: the running app over a stdio server. One skill is asked
  about, loaded and not asked about again, and one is not what its list says.

The `#[ignore]`d live test loads every skill of two public servers:

```sh
cargo test --test live_mcp skills -- --ignored --nocapture
```
