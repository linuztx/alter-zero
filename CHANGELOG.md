# Changelog

All notable changes to Alter Zero are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

A release's notes on GitHub are generated from its section below
(`scripts/release.sh notes`, see `docs/distribution/release.md`), so the entry written
here is the entry users read. Changes land under **Unreleased** as they
merge; `scripts/release.sh prepare X.Y.Z` rolls that section into a dated
release heading when a version is cut.

## [Unreleased]

### Added

- **Llama.cpp.** `/login` → **Sign in with a local model** now lists
  Llama.cpp: start `llama-server`, press **Enter** on its address, and pick
  its model in `/model`. The footer shows the context window the server really
  runs with, **Ctrl+T** offers the thinking levels the model's template takes,
  and a server over a whole folder of models lists them all. A conversation
  that outgrows the window ends on the `--ctx-size` to restart with. A
  `[providers.llamacpp]` block you already wrote keeps working.
  [Connect a local model](docs/guides/connecting-models.md#connect-a-local-model)

- **`/fast` on Claude models.** Claude Opus 5.5, Fable 5.2 and Mythos 5.2 can
  answer up to 2.5 times as fast for twice the token price, with an API key or
  the Console sign-in alike. Claude Opus 5 can too, if Anthropic has given your
  account access. `/fast` turns it on and off, and the footer shows `fast` while
  it's on. Past the fast limit your message is answered at standard speed
  instead of failing: the footer says `fast paused`, and fast mode comes back by
  itself. Turned off while the agent works, it stops at the agent's next
  request, on ChatGPT models too.
  [Use a faster speed tier](docs/guides/connecting-models.md#use-a-faster-speed-tier)
- **Persistent mode for long-running tasks.** Some ChatGPT models can stay with
  work that is mostly waiting, such as a deployment or a long build: they
  check, wait, check again, and hand back when it is done. `/persistent` turns
  the mode on and off, and is listed when your model has it. A wait shows as
  `● Sleeping…` with how long it is for. A message from you ends it early, as
  does a background command that finishes, and **Ctrl+B** has the model check
  now. It can answer you, or ask you something, and go on working. OpenAI gives
  the model 24 hours for each turn in it and asks for them to be used, so it
  checks its work more, and spends more of your plan, even on a small task. The
  mode stays with the conversation you turned it on in, so a new one starts
  without it.
  [Keep it on a long-running task](docs/guides/connecting-models.md#keep-it-on-a-long-running-task)
- **`ultra`, for big jobs that divide.** The newest ChatGPT models list it above
  `max`, and choosing it made every message fail with `Invalid value: 'ultra'`.
  It now does what it does in Codex: the agent hands parts of the job to
  subagents without being asked. It uses the most of your plan, so you choose it
  in `/effort`, **Ctrl+T** skips it, and a new conversation goes back to the
  level you had before.
  [Set how hard it thinks](docs/guides/connecting-models.md#set-how-hard-it-thinks)

### Fixed

- **`ALTER_ZERO_API_KEY` is no longer sent to local servers.** With that shared
  key set, opening `/model` sent it to the default addresses of Ollama and LM
  Studio on your machine, whether or not you ran them, and listed both as
  unavailable. It is now tried for hosted providers only. If your own server
  relied on it, enter the key in `/login` under **Sign in with a local model**.

- **A local server's context window stays current.** The window of a model in
  LM Studio, or any local server without a key, was read once and then
  remembered, so after you raised it the conversation was still compacted at
  the old size until you opened `/model`. It is now read again at every launch
  and after every turn, which also fills in the gauge for a model your first
  message loaded.
  [Connect a local model](docs/guides/connecting-models.md#connect-a-local-model)

- **A resumed conversation keeps its speed.** A `/fast` switch was left out of
  what a conversation remembers, so `--continue` and `/resume` went back to the
  speed the session had started at, even to fast after you had turned it off.
  They now come back at the speed you left it at.
  [Resume a conversation](docs/guides/saving-and-resuming.md#resume-a-conversation)
- **Resuming a conversation leaves your defaults alone.** Going back to one could
  make the thinking level and the speed it was left at the ones every new session
  in that directory starts with.
- **Two messages in one reply no longer run together.** A ChatGPT model can send
  an answer and then say where the work stands, and the second started right on
  the end of the first: `doneThe rollout is still going on.` Each is a paragraph
  of its own now, from Grok and Meta models too.
- **Auto mode lets a step through once what it waits for is done.** Asked to
  publish a package once the tests pass, the agent ran them and was then blocked:
  the safety check never sees what a command printed, and waited for a result. It
  knows now how each command, subagent or MCP task ended, or that it is still
  running, so the publish goes through after a test run that ended with exit code
  0, and after no other. A step that waits for some text, such as "once it says
  ready", takes a command that tests for it, which the agent is told to run, or
  your word.
  [How the reviewer works](docs/guides/permissions-and-safety.md#how-the-reviewer-in-auto-mode-works)
- **A corrected command gets a fair look in auto mode.** Once the safety check had
  stopped a command, it mostly stopped the corrected one too, and then the next
  step you had asked for. It is told now why it stopped the first.
- **The agent is told when a subagent goes back to work.** A message the agent
  sent as a subagent was writing its last reply started it again without a word,
  so what it had just been asked for was taken as done. The agent hears of it now,
  and you see `Agent "…" is running again`.
- **A `-p` run prints its answer when a summary lands right behind it.** In a
  conversation with a `/goal`, a background summary that finished as the run did
  left the output empty, with exit status 0.
  [Choose the output](docs/guides/scripting-and-ci.md#choose-the-output)
- A model you resume or switch to while the session is still starting is asked
  about in full. A late answer about the model it started on could end that
  early, and leave the context gauge or `/fast` missing until the next launch.

- **A rewind is immediate, however long the conversation.** **Esc Esc**
  **Enter** wrote the whole conversation to the terminal again before the
  screen came back: over ssh to a small VPS, seconds in which no key was read.
  The screen is painted first now, and your scrollback fills in behind it, as
  fast as your connection takes it. Resizing the window, `/resume`, `/theme`,
  closing a prompt and the **Esc** that takes a message back before the reply
  starts went the same way and are as quick.

- **Stepping back a second time doesn't wait.** The transcript **Esc Esc** and
  **Ctrl+O** open was rendered from its first message again after every rewind.
  What still stands in it is kept.

- **With checkpoints on, a rewind doesn't wait for Git.** Your files are put back
  behind the conversation, which is on the screen already and takes your keys.
  What you send before they are done waits for them.
  [Undo file changes with checkpoints](docs/guides/permissions-and-safety.md#undo-file-changes-with-checkpoints)

- **Less to send over ssh.** A colour goes to your terminal when it changes, no
  longer with every word, which takes over a quarter off what a conversation
  costs to draw.

## [0.26.0] - 2026-12-31

### Added

- **Your next message, suggested.** When a reply is finished, the message you
  are likely to send next appears dim in the empty input box: a yes to what the
  agent offered, or the next step of the plan. **Tab** takes it, typing hides
  it, and deleting what you typed brings it back. Nothing is sent until you press
  **Enter**. Each one is a small extra request to your model;
  **Prompt suggestions** in `/settings` turns them off.
  [Take the suggested message](docs/guides/everyday-use.md#take-the-suggested-message)

- **MCP servers can bring skills.** A server's own instructions for working
  with it, such as how to write your release notes, are listed under `/` as
  `/server:skill`, beside your own. The agent can load one too. It asks you
  first, except in `master` mode, since a skill's text is somebody else's
  instructions, and it never reads a file that isn't the one the server listed.
  [Use a server's skills](docs/guides/using-mcp-servers.md#use-a-servers-skills)

- **MCP servers' resources.** The agent finds and reads the pages, logs and
  other data your servers offer. To point it at one, type `@`: they are listed
  under your files. It asks you before it reads an address the server never
  listed.
  [Point the agent at a server's resources](docs/guides/using-mcp-servers.md#point-the-agent-at-a-servers-resources)

- **Long MCP jobs in the background.** A server can go on with a slow call, such
  as a render or a report, while you go on with the conversation. The job goes
  straight to the list behind **↓**, which shows what the server says it is doing
  and can stop it. The agent gets the result when it is done. A remote server's
  job goes on when you quit, and its result comes once you resume.
  [Long-running jobs](docs/guides/using-mcp-servers.md#long-running-jobs)

- **Answer an MCP server's questions.** A tool can ask for your approval, for a
  few details or for a visit to a web page while it runs. The question takes the
  input box's place, with the server's name in its title. What you answer goes to
  the server alone.
  [Answer a server's question](docs/guides/using-mcp-servers.md#answer-a-servers-question)

- **Move to another directory with `/cd`.** `/cd ~/dev/api` or `/cd ../web`
  takes the session there without quitting, and the conversation comes along
  with a note that tells the agent where it is now and where it was. The
  directories the path can go on to are listed as you type, and **Tab** writes
  one in. `/cd` alone goes home and `/cd -` goes back. Within a git repository
  your settings and permission rules come with you. Anywhere else the ones
  saved for that directory apply, and a conversation you bring stays in its
  permission mode unless that directory's is stricter.
  [Move to another directory](docs/guides/saving-and-resuming.md#move-to-another-directory)

### Changed

- **Recaps are ready sooner.** A conversation you leave is recapped after five
  minutes, where it took half an hour. A directory where you chose another
  wait keeps it, and **Auto recap** in `/settings` has the half hour still, or
  `never`.
  [Catch up after a break](docs/guides/everyday-use.md#catch-up-after-a-break)

- **A recap says how long it takes.** `/recap` counts the seconds while it is
  written, as in `● Recapping… (3s)`, and the finished one keeps them beside
  its name: `● Recap · 4s`.
  [Catch up after a break](docs/guides/everyday-use.md#catch-up-after-a-break)

- **The footer says whose model you're on.** The provider follows the model
  and its modes, as in `gpt-6.1-terra high (chatgpt-codex)`; in a narrow
  terminal it is the first thing left out. The context count is in
  whole thousands from ten thousand up: `24k/258k` where it said
  `23.7k/258.4k`.
  [Choose a model](docs/guides/connecting-models.md#choose-a-model)

- **Tips change more often.** The `⎿  Tip: …` row under the status line still
  shows up three seconds into a turn, and now moves on to the next tip every 15
  seconds. It took three minutes, so most turns only ever showed one.
  Turn tips off with **Show tips** in `/settings`.
  [Follow its progress](docs/guides/everyday-use.md#follow-its-progress)

- **`/mcp` says what a server has on one row**, as in
  `Capabilities: 327 tools · 1 resource · 13 prompts · 1 skill`. Tools and
  prompts each had a row for their number. The resources and the skills have
  their own lists, like the tools and the prompts.
  [See and control your servers](docs/guides/using-mcp-servers.md#see-and-control-your-servers-with-mcp)

- **Agents don't wait for each other's MCP calls.** Two agents that called one
  server at once took turns, so a call of two minutes held the other one up for
  as long.

- **Spinners that move like what they draw.** The styles in `/spinner` all
  hurried, whatever they drew. Now each keeps its own pace: `tide`, `ripple`
  and `helix` are slow, `sparkle`, `gravity` and `heartbeat` are steady, and
  `comet`, `whirl` and `bars` are fast. Five of them are new, and `comet`,
  `sparkle` and `bars` are drawn again from scratch. What moves wears your
  theme's colours and what rests is dim. Type `slow`, `steady` or `fast` in
  the picker to list one group.
  [Change how it looks](docs/guides/configuration.md#change-how-it-looks)

- **A mark where each turn ends.** The line that sums up a finished turn now
  opens on a small star, as in `✻ Hatched for 12s · 11:14 PM · 8.2k tokens`.
  It was as plain as the lines each step leaves (`Read 2 files`,
  `Thought for 3s`), so the end of a turn was easy to scroll past.
  [Follow its progress](docs/guides/everyday-use.md#follow-its-progress)

- **MCP prompts read like your skills under `/`.** A prompt's row now says
  `[MCP]` ahead of what it does, in the column where a skill's says
  `[Skill]`. It said `(MCP)` right after the name, so the two never lined up.
  Where a prompt's name is too long for that column, all the prompts' tags
  move past it together.
  [Run a server's prompts](docs/guides/using-mcp-servers.md#run-a-servers-prompts)

- **A clearer `/login`.** The first page counts what you have connected and
  names what each way in signs in to, and **1**, **2** and **3** open one. The
  lists have titles, are in alphabetical order, line every status up in one
  column and describe the highlighted provider beside it. The pages that ask
  for a key or an address say which variable and file it is saved to, and
  **Esc** goes back to the row you came from. `/logout` has the same look and
  says where each sign-in is saved.
  [Pick a way to connect](docs/guides/connecting-models.md#pick-a-way-to-connect)

- **Background shells say more.** The list behind **↓** shows how long each
  shell has been running, and under it what the highlighted one is for and
  who started it: you, the main agent or a subagent. A shell's own page leads
  with its command, and a long line of output keeps its start and its end
  instead of losing the end. The box around the output is as tall as what the
  shell has printed, and says so when there is more than its last ten lines.
  On a short terminal it gives up rows so the command stays in view. A hook's
  command in `/hooks` is drawn in the same box, its label in the border.
  [Run things in the background](docs/guides/everyday-use.md#run-things-in-the-background)

- **Finished background shells are kept.** They used to vanish from the list
  behind **↓** as they ended, and what they had printed with them. Now the
  list's last row counts them, as in `Earlier in this session (3)`, and
  **Enter** on it shows how each ended: `✔ exit 0`, `✘ exit 101` or
  `✘ stopped`. **Enter** on one shows when that was and the last lines it
  printed, and a page you have open as its shell ends stays open. As before,
  the list opens only while a shell is running. They are saved with the
  conversation: resume it and they are listed again, along with any shell that
  was still running when you quit, as `✘ stopped`.
  [Run things in the background](docs/guides/everyday-use.md#run-things-in-the-background)

- **Settings you can read at a glance.** `/settings` lists its settings in
  groups, nine rows at a time instead of five, and a switch says `✔ on` or
  `◯ off` where it said `true` or `false`. Beside the list are the values the
  highlighted setting can take, the one in force lit and the default marked.
  You had to press **Enter** through them to find out. **←** and **→** move
  along them. A setting you can't change here reads `unavailable` and says
  why, and the line under the title says whether a change is saved for this
  directory or for every one. **Max tool calls** reads `no limit` instead of
  `0`, and the notice that a turn hit the limit says so too.
  [Change settings](docs/guides/configuration.md#change-settings)

- **Every picker's search field says what it searches.** In `/mascot`,
  `/theme`, `/spinner` and `/plugins` the line beside `❯` was blank until you
  typed. It now reads `Search by name or description`. The keys at the foot of
  the page follow what you type: `Esc to clear` once there is something to
  clear, and no `Enter to choose` where nothing matches.
  [Change how it looks](docs/guides/configuration.md#change-how-it-looks)

- **A clearer `/secrets` page.** Your secrets are listed by name, and the
  highlighted one shows its placeholder and its whole context beside the list,
  or under it on a narrow terminal. Each secret had all of that on one row,
  which cut a long context short. In the form, one line under the fields says
  what becomes of the one you are in, such as the placeholder a name makes.
  **d** asks before it deletes and shows the keys that answer; **Esc** now
  keeps the secret, where it used to close the page.
  [Give the agent credentials it never sees](docs/guides/permissions-and-safety.md#give-the-agent-credentials-it-never-sees)

- **A `/plugins` page you can read.** Your installed plugins are listed under
  a heading of their own, over the ones you can install, nine rows at a time
  instead of five. The highlighted plugin is described beside the list, or
  under it on a narrow terminal: its version, marketplace and author, what it
  does and what it adds, and if it wasn't loaded, why. Every row used to end
  on its own description, cut short. A newer version is a status of its own,
  `▲ update`. The tabs hold still as **←** and **→** move along them, and the
  keys at the foot of the page say what they do to the highlighted plugin, as
  in `Space to disable`.
  [Install a plugin](docs/guides/using-plugins.md#install-a-plugin)

- **The official `flaredantic` skill.** The built-in skill for sharing a local
  service is now [Flaredantic](https://github.com/linuztx/flaredantic)'s own.
  Tunnels run in the background with a time limit, and Tailscale Funnel, Pinggy,
  localhost.run and bore join the providers. It needs `flare` 0.2.0 or newer:
  `pip install -U flaredantic`.
  [The built-in skills](docs/guides/using-skills.md#the-built-in-skills)

- **Quieter dots in the status line.** The `·` before `Thinking for 3s`,
  `offline for 5s` or `retrying 1/3` lit up purple or yellow with the words
  after it. Now every dot stays dim, and only the words are coloured.
  [Follow its progress](docs/guides/everyday-use.md#follow-its-progress)

- **An amber spinner while you're offline.** It stayed blue beside the amber
  `Waiting for internet…`. Now the two match in every spinner style, and the
  spinner takes its usual colours back once the connection returns.
  [`Waiting for internet…`](docs/guides/troubleshooting.md#waiting-for-internet)

### Removed

- **The built-in `skill-creator` skill.** `alter-zero` helps you write a skill
  now, following the [skills guide](docs/guides/using-skills.md#write-your-own):
  ask for one, or open your message with `/alter-zero`. The next launch removes
  your copy unless you edited it: an edited `skill-creator` stays as a skill of
  your own.

- **The `wave`, `dots`, `blocks`, `pulse` and `line` spinners.** If you had
  picked one of them, you are back on the last style you chose in any folder,
  or on `gravity`, which is still the default.

### Fixed

- **`/recap` knows what you answered.** It never saw the questions the agent
  asked you or what you picked, so after the first of three jobs you had chosen
  it said that nothing was left open. The suggested message reads them too, and
  no longer says that nothing was asked.

- **`/recap` can quote your code.** It failed with `the model gave no recap`
  about half the time when it had something like `greet(name="world")` to tell.

- **A conversation's title keeps the quotes in it.** A title that began and
  ended on a quoted word, such as `` `getUser` or `fetchUser` ``, lost its first
  and last mark and read ``getUser` or `fetchUser``.

- **A hook's `ask` is heard for every tool.** When a `PreToolUse` hook answered
  `ask` for a tool that never needs your approval, such as `Read` or `BashKill`,
  the call ran unasked. Now you get a prompt that says a hook wants one.
  [Using hooks](docs/guides/using-hooks.md)

- **Auto mode runs what you asked for.** Its reviewer blocked `sudo`, a cron
  job, an email or a script outside the project even when you had told the
  agent to do exactly that, and blocked it again when you answered "yes, go
  ahead". Now your own words count: name the command, the script or the
  result, or allow a kind of action ("you can use sudo for apt"), and it runs.
  Nobody else's words do, nor does a skill that came with a repository, and a
  few things, such as wiping your home directory, are refused whoever asks.
  The third refusal in a row is put to you instead.
  [How the reviewer works](docs/guides/permissions-and-safety.md#how-the-reviewer-in-auto-mode-works)

- **Auto mode's reviewer remembers what you said.** Switching the model or its
  thinking level, changing a setting or resuming a conversation emptied its
  memory, so it refused what you had asked for minutes before. It also never
  saw a message you sent while the agent was working, your answers to the
  agent's questions, or more than the first 500 characters of a long message.
  After a `/cd` or `/worktree` it knows which directory you said what in. It
  goes back 150 messages, and a limit you set ("never use sudo") is the last
  thing it forgets.

- **A question from the agent shows each choice whole.** A long one ran off
  the edge of its row with nothing to say so, and picking it agreed to words
  you couldn't see. It wraps now, and where the terminal is too small to show
  all of it, the hint says so and the choice isn't taken.

- **Auto mode's reviewer reads the scripts a command runs.** All it saw was
  `bash cleanup.sh`, so it refused scripts it couldn't see into, and let
  through one the agent had written to do something else than you asked. A
  script you name may do what it's for, but not what its name wouldn't tell
  you, such as a `test.sh` that adds a cron job. The script goes to the
  provider you are using, with any stored secret's value left out.

- **`/worktree` no longer flickers outside a git repository.** It put up a
  page to read the repository, found there was none, and took the page down
  again in the next frame. The input box now stays where it is and a message
  above it says why. In a repository the menu opens in one step.

- **A long call to an older MCP server brings its answer.** Such a server may
  close the connection while a tool works and hand the answer over later. The
  call failed at that point. Now the answer is fetched when it is ready.

- **What an MCP server changed while it was cut off is seen.** A server says
  when its tools change, over a connection that a proxy or a restart can cut.
  What it said meanwhile was lost, and the agent kept the old tools until you
  reconnected. They are now looked up again.

- **An older MCP server isn't taken for a new one.** One that answers a question
  it doesn't know with nothing in particular was spoken to in the newest
  revision of MCP, and its calls could fail.

- **MCP tools load the first time.** Some models put a dot in a tool's name as
  they load it, as in `mcp__github__.create_issue`. The search answered
  `No matching tools`, and the agent had to search again. It is now told how
  the name is written, and a name with the dot loads its tool too.

- **MCP tools that could never run are no longer offered.** Servers of the
  2025-11-25 protocol can have tools that only run as an experimental kind of
  job, since withdrawn. The agent was offered them, and every call failed. The
  server's page in `/mcp` now names them, with the reason.

- **A session takes less memory.** On Linux the code a turn runs was scattered
  over the whole program, so your first message brought most of the program into
  memory, and it stayed there. That code is now kept together, and so is more of
  what a session runs before it and what you and the agent do after it. After two
  turns a session takes 16.8 MB, where 0.25.0 took 23.2 MB, and in everyday use
  18.1 MB, where it took 24.7 MB. A conversation you resume takes 13.5 MB, where
  it took 18.4 MB. At rest a session takes 7.5 MB, where it took 8.7 MB, and the
  first one you open in a day 9.6 MB, where it took 14.1 MB.

- **MCP servers take less memory.** Everything a server lists was kept several
  times over, at many times its size, and 0.25.0 could end up keeping it once
  more. On Linux the code that talks to a server was also scattered over the
  whole program, and is now kept together. A session at rest takes 10.2 MB with
  one small server connected, where 0.25.0 took 13.6 MB, and 11.5 MB with one of
  300 tools, where it took 21.0 MB. Once the agent has used their tools it takes
  19.3 MB with four servers, where it took 27.3 MB.

- **One broken tool doesn't cost you an MCP server's others.** A server that
  cut a description in the middle of an emoji didn't connect at all, since its
  whole list couldn't be read. Now only that tool is left out.

- **A very long line of output is no longer cut without a word.** Of a one-line
  JSON file or a minified bundle the agent read the middle, or nothing at all
  when another line came after it, and the log it was sent to for the rest
  held only the line's first 8,192 characters. It now reads both ends with a
  count of what is missing between them, and the log holds the whole line.

- **A stored secret in an MCP server's instructions stays hidden.** The agent
  reads what a server says on how to use it, and got a value in there as it was.
  It now sees the placeholder.

- **A stored secret printed over two lines stays hidden.** Where a background
  command on Windows, or anywhere without a terminal, printed the lines one by
  one, the ↓ manager and the notice when it ended showed the value.

- **Output with no line break at its end is read in zsh and fish.** In a shell
  the agent had open, `cat api.json` or a `curl` whose answer ends without one
  came back as if it had printed nothing, because the shell's next prompt was
  drawn over it.

- **A command at work is no longer taken for one asking you something.**
  `docker run -it`, `esbuild --watch` and other programs that listen for keys
  while they work were reported as waiting for input within half a second of
  going quiet, and waiting on them returned at once. So was every command run
  in a shell with a stopped or background job, such as `cat &`.

- **Starting a small server no longer holds the agent for two minutes.** One
  that blocks until somebody connects, as a first server in Python or Rust
  does, looked busy, so the call that started it ran out its whole wait. It
  now comes back after ten quiet seconds, as other servers do.

- **A question that ends its line is seen as one.** `Continue? [y/N]` with
  the cursor on the next line looked like any other output behind `sudo`,
  `ssh` or `docker run -it`, and everywhere on a Mac, so the agent waited for
  a program that was waiting for it. It now reads the words, and answers.

- **`Reading package lists... ` is not a question.** Under `sudo`, behind
  `docker run -it` or `ssh`, and everywhere on a Mac, a command that paused
  with its line unfinished was reported as waiting for input half a second
  later, and the agent could type an answer nobody had asked for.

- **A program reading behind `sudo` or `script` is seen waiting at once.** Run
  as root, `sudo` gives a command a terminal of its own, and one that read it
  without a prompt was reported as still running, ten seconds later.

- **A long line typed into a program arrives whole.** The terminal keeps 4,095
  characters of a line (1,023 on macOS) and dropped the rest, so a long token
  or a one-line JSON answer reached the program cut short, and neither it nor
  the agent was told. On macOS the end of a long text could also be missing
  from what the terminal showed, and the program's answer ran over it.

- **A wait of less than a second waits.** Asked to give a command 0.3 seconds,
  the app rounded that to 0 and started it in the background instead.

- **Stopping a shell in a container stops the container.** A shell ignores the
  signals a command is asked to stop with, so `docker run -it … bash` was
  killed outright and its container ran on. It is hung up on first now, as a
  closed terminal does. Stopping a program back at its prompt also takes one
  second rather than two.

- **The agent hears that a server it started with `&` was stopped.** What a
  command leaves running stops with it, and the agent was meant to be told, but
  the terminal nearly always ended the server first and nothing was said: the
  next `curl` just failed. The notice of a command that ended in the background
  never said it at all, and does now.

- **Output lost in a `>(…)` is mentioned.** `make > >(tee build.log)` ends
  without waiting for `tee`, so the last lines, or all of them, were missing
  with no reason given. The agent is now told, and to use a pipe instead.

- **The agent knows when you stopped the command it was waiting on.** Pressing
  `x` on it in the ↓ manager read as a crash, and the agent could start it
  again.

- **An agent hears what became of a command it started.** When a subagent
  waited on one of the main agent's, or stopped it, the main agent was never
  told that it had ended. The notice of a command an agent stopped also says
  so now, where it could say that you had.

- **Esc no longer rushes a stop.** Pressed while the agent was stopping a
  command, it left the command no time to clean up, and the agent was not told
  that it had ended.

- **A command too long to run says what to do.** One holding more than 128 KB,
  such as a big file written inside it, failed with `Argument list too long`.
  The agent is now told to put the text in a file and have the command read it.

- **A background command that asks without a prompt is noticed.** A bare
  `read`, or one that comes up long after the command started, waited for
  good: the agent took the command for one still running. It is told within
  seconds now, as it is of any other question.

- **A question on a terminal that nothing had open is seen.** A command whose
  output all goes to a file, `nohup ssh-keygen …` for one, opens the terminal
  again to ask for a passphrase, but the app had stopped reading it: the agent
  saw a command at work, and one that printed much there never ended.

- **A program that ends without reading its input is let go of.** When it had
  been typed more than about 20 KB, the app kept its terminal and two threads
  until you quit.

- **A server you mean to keep running doesn't hold its command.** One started
  with `setsid`, which outlives the command on purpose, kept the app reading
  the command's output for as long as it ran: where a command has no terminal,
  its result came only once the server ended, and elsewhere two threads and a
  terminal stayed behind.

- **`bashlist` says where a session stands now.** A session nobody waits on is
  checked less and less often, and the list, like a `bashwait` of zero seconds,
  went by the last check: it missed a program that had begun to read without a
  prompt, and named one that had given up reading. Both now look for
  themselves.

- **A session's exit is told once.** One that ended just as a call named it was
  reported by the call and again by a note, its keys were refused as if it had
  never run, and `bashkill` said it had stopped it. The call now reports the
  exit, and says that nothing was typed or stopped.

- **Jobs of a script with job control stop with it.** A script that runs `set
  -m`, or an interactive shell, gives what it starts with `&` a process group
  of its own, which ran on unseen after the command had ended. On Linux it now
  stops with the command, as anything else left running does, and the agent is
  told. A helper that has let go of the command's terminal runs on, as the one
  behind Colima's Docker does.

- **Stopping a `!` command in the background stops all of it.** What its script
  had started under job control (`set -m`) ran on after a stop in the ↓
  manager, and after the app had closed.

- **Quitting stops a command that has only just started.** One launched in the
  last moment before you quit ran on, with nothing left to stop it.

- **`&` in a comment starts nothing in the background.** A command that ended
  in a comment, a quote or a heredoc with `&` as its last character was started
  in the background, so the agent never waited for its result. One that does
  end in `&`, with a comment behind it, is started there now.

- **Text in other alphabets keeps its spaces.** Where the output was read in
  two pieces with the cut inside a letter, the space or mark after that letter
  could vanish: `слово и дело` reached the agent as `слово идело`. Accents
  written as a character of their own, as macOS does in file names, and the
  vowel signs of Thai and Hindi were lost from a running program's output.

- **The end of a long output keeps its last lines.** Where only the end fits,
  a line that began right at the cut was dropped, and a last line too long to
  fit came back empty.

- **A finished program no longer hides a working one.** Until its parent has
  collected it, a program that has ended can't be looked into, and a quiet
  build beside one could be reported as waiting for input. So could one beside
  a program whose name was cut inside a letter such as `é`.

- **Programs that wait or work are told apart on more Linux systems.** Some
  kernels don't list which programs a shell has started, and there a shell
  running a silent one looked like it might be asking something.

- **A password asked for without a prompt is named as one.** `read -s` prints
  nothing, so the agent was told that a program waited for input, not for a
  password, and right after the first of two it was told nothing at all.

- **A long paste is typed to its end.** A program that takes its time reading
  was reported as waiting for input while the rest of what the agent had typed
  was still on its way, so the agent could answer the same question twice.

- **The input box stands still while the agent works.** On a quick turn of
  short messages and tool calls the box flickered. Every new line scrolled the
  whole screen and drew the box again, and the box rose each time a thought or
  a call finished, then dropped as the next one started. New lines now come in
  above a box that isn't touched, and the rows a finished step gives back stay
  a moment for the next one to use. Then they close, however long the model or
  a command goes on working. A command that prints everything as it ends, as a
  search does, goes straight to its result: its output used to open for a blink
  and shrink again.
  If your terminal turns out to miss lines when you scroll up, there is a
  switch for it.
  [Lines are missing when you scroll up](docs/guides/troubleshooting.md#lines-are-missing-when-you-scroll-up)

- **One blank line under a code block.** While an answer was still coming, a
  block of code that had just ended left two blank lines above the status line
  until the next words arrived, and one more for each blank line in the code
  it paused on.

- **A full row of your message turns the corner.** Text ran right up to the
  edge of the window, with the cursor wedged in the last column. A row now
  ends a column sooner, and the character that doesn't fit starts the next one
  and takes the cursor along.

- **An answer stays on screen while you resize the window.** All but its last
  few lines blinked away at every step of the drag, in the main conversation
  and in an agent's. Behind a page too tall for the window they were gone until
  you closed it.

- **A notice in the middle of an answer can't crash the app.** When a line such
  as the one `/goal` prints landed right after a blank line from the model, the
  rest of the answer could lose its first letters, and if it went on in Chinese
  or Japanese or with an emoji, Alter Zero closed.

- **A model stuck on one character can't crash the app.** Some models get
  caught writing the same thing over and over. Thousands of `>`, `*` or `1. `
  on one line closed Alter Zero, by crashing it or by using up the computer's
  memory. Such a line now shows as plain text once it goes too deep. A long
  line of backticks that nothing closes no longer slows the app down either.

- **Emoji such as ⚠️ and 1️⃣ stay whole.** When the text on a row changed into
  one, some terminals drew the emoji and lost it again. In tmux it could leave
  a gap in the line around the input box or in a table, or a mark in the box
  after you deleted it.

- **No empty dot before an answer.** A blank line that a model sent after a
  thought showed as a dot beside nothing and pushed the input box down two rows.

- **Bold text and code look finished from their first letter.** A reply still
  being written showed its raw `**` and backticks, and the line jumped and
  changed colour as the closing ones arrived.

- **A call shows its dot for as long as it runs.** The dot blinks, and a quick
  call could come and go in the half when it was off.

- **A long message stays put while you move through it.** Once it outgrew the
  box, the cursor was stuck on the last row and ↑ scrolled the text under it.
  Now the text moves only when the cursor reaches the edge. ↑ and ↓ also go
  exactly one row: over a long unbroken word ↓ could skip one, and ↑ could do
  nothing.

- **A letter and its accent stay one character.** Typed or pasted right before
  an accent of its own, a letter left the cursor between the two, and
  **Backspace** took the letter and left the accent.

- **Pasted tabs stay tabs.** Each one in a short paste became a single space
  before the agent read it, so Go code and Makefiles lost their indentation.

- **A paste goes where you are typing.** On a page with nothing to type in,
  such as `/hooks` or an approval prompt, it landed in the message hidden
  behind it. In every list with a search it is searched for, so
  `Verbose output` copied from the docs finds the setting. Pasted feedback on
  a request you turn down reaches the agent as you wrote it: over 1,000
  characters it arrived as `[Pasted Content 1500 chars]`, and a leading `!`
  was dropped.

- **You can see what you are typing in every field.** A long search, API key,
  server address or token showed its start and hid the end you were typing.
  Long feedback and long answers scroll in their own field, so the question
  above them stays on screen.

- **An approval prompt names the whole file.** A long path, and the question
  about it, were cut at the edge of the window with nothing to say so. Both
  wrap now, and what is cut short in the question prompt and the `@` list ends
  on `…`.

- **Arabic, Hebrew, Khmer and half-width Japanese keep their last letters.** A
  full line could lose them past the right edge.

- **A window resized while Alter Zero starts.** Under `docker run -it` or a
  tiling window manager the first resize went unnoticed, and the box had the
  wrong width, or the screen stayed blank, until the next one.

- **Copied lines bring far fewer trailing spaces.** Every line in the
  scrollback used to carry the blanks that filled its row.

- **One line for one run of commands and reads.** When the agent asked for a
  command and a file change together, the commands before them were summed up
  too soon: `Ran 1 shell command` showed twice in a row, until a resize made
  it `Ran 2 shell commands`.

- **Counts that agree with what they count.** One token is `1 token` and one
  hidden line is `+1 line`.

- **`/settings` shows the temperature you set.** One of your own, from
  `settings.json` or `ALTER_ZERO_TEMPERATURE`, was rounded to one decimal
  place, so `0.99` read `1.0`.

- **The `gravity` ball reaches the right wall.** It used to turn back one dot
  short of it.

- **Stopping a background shell stops the one you highlighted.** When a shell
  above it in the list finished, the highlight slid onto the next command, and
  **x** stopped that one instead.

- **A paste over the list of background shells stays out of your message.** It
  used to land in the draft hidden under the list.

- **A command moved to the background keeps its running time.** The list behind
  **↓** used to count from the move, so a build you had watched for two minutes
  read `0s`.

## [0.25.0] - 2026-12-24

### Added

- **Catch up with `/recap`.** It says where the work stands and what comes
  next, in a few sentences written by the model you are using. When you have
  been away for half an hour and the agent has nothing left to do, one is
  written without asking, so it is there when you come back. The agent never
  reads it. **Auto recap** in `/settings` changes the half hour, or stops
  them with `never`; `/recap` stays.
  [Catch up after a break](docs/guides/everyday-use.md#catch-up-after-a-break)

- **Run a skill with `/name`.** Open a message with a skill's name and say
  what you want: `/web-search what changed in the newest Postgres release?`.
  The skill is loaded before the agent reads the message, and loaded again
  when a long task is compacted. If it can't be loaded, the turn stops with
  the reason and the agent isn't asked. `/` lists your skills under the
  commands, tagged `[Skill]`, and Enter on one fills in its name. A skill the
  agent has just written for you is there as soon as it finishes. It works
  while a turn runs, in a subagent's view and with `-p`. `$name` still
  mentions a skill anywhere in a message and leaves the choice to the agent.
  [Run a skill by name](docs/guides/using-skills.md#run-a-skill-by-name)

- **Choose who may start a skill** in its `SKILL.md`.
  `disable-model-invocation: true` keeps it to you: only `/name` starts it,
  and the agent is no longer told about it. `user-invocable: false` keeps it
  to the agent. Both keys were ignored before.
  [Write your own](docs/guides/using-skills.md#write-your-own)

- **Update on Windows with `az update` or `alter-zero update`.** The daily
  notice now gives the command. It verifies the Windows ZIP, updates the
  copy you started and refreshes its `az.exe` link. Older builds need a
  [one-time manual upgrade](docs/guides/updating.md#update-on-windows).

- **Sign out with [`/logout`](docs/guides/connecting-models.md#change-or-remove-a-sign-in).**
  Pick a provider and confirm to remove its saved API key or OAuth sign-in.
  The picker marks the credential your session is using, warns before
  signing out switches the session to the offline demo, and tells you when
  your shell still supplies the credential.

- **Compare startup, CPU and RAM** for Alter Zero, Claude Code, Codex CLI
  and OpenCode on Linux. The benchmarks measure
  [time to first input](docs/performance/startup.md#startup-across-configured-coding-harnesses),
  [CPU while editing](docs/performance/input-latency.md#active-cpu-across-configured-coding-harnesses)
  and [idle CPU and RAM](docs/performance/idle-cpu.md#idle-cpu-across-configured-coding-harnesses).

- **Add an MCP server without restarting.** Ask the agent to run
  `az mcp add`, then send your next message or open `/mcp`. Review the
  command or URL, press Space to select the server, then press Enter
  to use its tools on that turn.
  [Using MCP servers](docs/guides/using-mcp-servers.md#use-a-new-server-in-the-same-session)

- **Run your MCP servers' prompts as slash commands.** Every prompt a
  connected server offers is listed under `/` as `/server:prompt (MCP)`.
  Press Enter to send it, with its arguments after the name: a list under the
  box says what they are, and ↑/↓ go from one to the next. The conversation
  shows the command over one `Loaded prompt` line, Ctrl+O shows the text the
  server gave, and `/mcp` lists each server's prompts.
  [Run a server's prompts](docs/guides/using-mcp-servers.md#run-a-servers-prompts)

- **Connect Meta with a Model API key or a Muse subscription** in `/login`.
  Choose **Meta** to paste a [Model API key](https://dev.meta.ai/api-keys)
  or **Meta Muse** to sign in with a device code.
  Pick a [Muse chat model](docs/providers/meta.md) in `/model` to use its
  million-token window, image input, thinking levels and prompt caching.
- **The turn summary says when the turn finished**, after how long it took:
  `Glimmered for 3s · 11:14 PM`. A conversation resumed on a later day names
  the day too (`Dec 17 at 11:58 PM`). Turns recorded by older versions show no
  time.
  [Status indicator](docs/screen/status-indicator.md#the-finish-time)

### Changed

- **The model's thinking is hidden by default.** **Hide thinking** in
  `/settings` now starts at `true`: the status line still says
  `Thinking for 3s`, and the reasoning is left out of the conversation,
  Ctrl+O and `-p --output-format stream-json`. Turn the row off to see it in
  a folder, or set `ALTER_ZERO_SHOW_THINKING=1` for one run. Settings files
  never recorded the old default, so a folder where you were seeing the
  thinking hides it until you turn the row off there.
  [Change settings](docs/guides/configuration.md#change-settings)

- **Compare models before switching.** `/model` aligns provider tags beside
  the visible model ids. Search accepts both `chatgpt-codex` and
  `chatgpt_codex`. The highlighted model’s context window and capabilities
  appear below the list.
  The search field and keyboard guide explain how to filter and select.
  Provider failures appear once with the reason.
  [Choose a model](docs/guides/connecting-models.md#choose-a-model)

- **The `$` skill picker lines up with the `/` menu.** A skill is listed the
  way your message will name it, `$web-search`, and its description starts
  where the `/` menu's do, so the column no longer shifts as you scroll.
  [Mention a skill](docs/guides/using-skills.md#mention-a-skill-in-a-sentence)

- **A tool search shows how many tools it loaded, not their names.** Under
  `ToolSearch(…)` you now read `Loaded 2 tools`. The search above it already
  names them, and an MCP server's long names could fill the row.
  [Tool search](docs/tools/tool-search.md#on-screen)

- **Built-in skills are shorter and more direct.** Each says what to do and the
  rules that matter, and leaves the detail in files the agent reads only when it
  needs them. Five of the six prompts went from 50 KB to 20 KB in all, so a
  loaded skill takes up less of your context window. `imagegen` keeps its whole
  prompt.
  [The built-in skills](docs/guides/using-skills.md#the-built-in-skills)

- **The agent's own prompts are shorter.** The system prompt, auto mode's
  safety reviewer, `/recap`, conversation titles, `/init`, `/compact` and
  subagents say the same in fewer words, so each request costs fewer tokens.
  Auto mode's reviewer now knows a Windows PowerShell command when it reads
  one. `/init` reads the repository before it writes, and says so and stops
  where an `AGENTS.md` already exists.

- **`web-search` moves on by itself when a provider fails.** Its six scripts are
  now one, which asks Keenable, Exa, Parallel, Tavily and Jina Reader in turn
  until one answers, where the agent used to pick the next script itself. It
  reads PDFs, says when it cut a page short and what reads the rest, and never
  sends a private address such as `localhost` to a provider. The old scripts'
  own options are gone: for `--site`, put `site:docs.python.org` in the query.

- **`yt-dlp` is for any site, not only YouTube.** The skill never said which
  sites it covers. It now names TikTok, Instagram, X, SoundCloud and over a
  thousand more, so the agent uses it for those links too, and it tries a link
  before telling you a site isn't supported. From a playlist, a channel or a
  podcast feed it takes one item, unless you ask for more.

- Clock times drop their leading zero: the user message's stamp in the Ctrl+O
  transcript reads `3:20 AM`, like `/usage` and `/resume` already did.
- On a narrow terminal, the `/archive` and `/goal` confirmations and the
  `/login` lists drop whole clauses from their key hint instead of cutting it
  off, so `esc close` or `esc back` stays visible.

### Fixed

- **Codex models load a skill on the first try.** The Skill tool now takes the
  skill as `name`, the key they send, instead of `skill`, so the first call no
  longer fails with a missing field. Calls that still send `skill` keep
  working. **A hook of your own that reads `tool_input.skill` needs to read
  `tool_input.name` too.**
  [Skills](docs/extensions/skills.md#the-tool)
- **A path on its own can be sent.** `/etc/hosts` and Enter goes out as a
  message, where it used to stay in the box under `No matching commands`.

- **Brief thinking phases** go straight to their summary with **Verbose
  output** off. The live thinking block and status label wait 150 ms, so
  a quick response no longer flashes extra rows above the prompt.

- **Scratchpad writes** no longer flash a file preview or push the prompt
  down while the file path is arriving with **Verbose output** off. Ctrl+O
  still shows the file as it streams.

- **Update notices** now appear when the daily check finds a new release
  but cannot save the result to `update.json`.

- **Long shell commands** no longer flash an extra row in narrow terminals
  when the line count grows just before the command finishes.

- **A streaming table of links** no longer leaves a band of blank rows
  between the table and the status line. While a link's address is still
  arriving, the reply shows its label, so the table no longer widens to the
  address and shrinks back when the link is complete. A link with no label
  shows its address as it arrives.
  [Clickable links](docs/rendering/links.md#a-link-still-forming)

- **`/mcp` keeps the right server selected** when the list changes.
  Removing or replacing an open server closes its details and clears
  any sign-in form.

- **Quitting or disabling an MCP server stops it** even while it is being
  asked for its tools again. One that didn't answer could be left running.

- **A message a hook refuses always comes back to the composer.** If the app
  had shown a notice while the `UserPromptSubmit` hook was deciding, the
  refused message stayed in the conversation and the model read it on the next
  turn. If a permission prompt or a question is open, what you are typing there
  stays, and the message is in the composer once you have answered.

- **Meta Muse sign-in** now identifies Alter Zero to Meta so the device
  request can get a code. If a redirect or web page intervenes, the error
  names the host to check.

- **Models stop reloading a skill they already have.** A loaded skill's
  instructions now end by telling the model that they stay in context and
  not to load the skill again, so a follow-up request of the same kind uses
  them without calling the Skill tool a second time.
  [Skills](docs/extensions/skills.md#load-once-while-the-instructions-remain-in-context)

- **Models stop reloading an MCP tool they already have.** Under **Tool
  search**, the search that loads a tool now tells the model that it stays
  loaded, so a later question about the same thing uses it without loading it
  again. A model that searches for it anyway is told it is already loaded,
  and its schema isn't sent a second time. The model also sees each tool
  under the one name it calls it by, so it seldom searches for the same tools
  twice in one reply.
  [Tool search](docs/tools/tool-search.md#loaded-once)

- **A message the model declines** is no longer sent two more times. On an
  OpenAI-style API the turn took it for an empty reply, asked again twice, and
  ended on the model having stopped without replying. It now stops at once and
  shows what the model said. A reply that Z.ai's content filter stops no longer
  looks finished either.
  [Messages from a provider](docs/guides/troubleshooting.md#messages-from-a-provider)

- **An Esc that arrives together with the next key** no longer types part of
  that key into the composer. Over a slow connection, Esc and then ↑ could
  leave `[A` in your draft.

### Removed

- **The built-in `jina-reader` skill.** `web-search` reads web pages and PDFs
  too, through Jina Reader among others, so use `/web-search` or `$web-search`
  in its place. The next launch removes your copy, and `web-search`'s old
  scripts, unless you edited them: an edited `jina-reader` stays as a skill of
  your own.

## [0.24.0] - 2026-12-18

### Added

- **Set a goal for the conversation** with `/goal <objective>`. The agent
  receives the objective and its active status together, so it can start
  without a lookup and keep working across replies until it finishes or
  needs help. Type `/goal` and a space to see **clear**, **edit**, **pause**
  and **resume**. Tab fills the selected word. Enter runs what you typed.
  The transcript shows the objective under **Goal set** and records each
  successful change. **Goal instructions** now shows follow-up prompts in
  `goal_update` blocks, separate from the original objective.
  [Using goals](docs/guides/everyday-use.md#set-a-goal)

- **`$web-search` uses Keenable** for web search and Markdown page reads
  without an API key. The bundled Python client needs no MCP setup, and the
  skill uses a connected Keenable, Exa, Parallel or Tavily MCP server instead
  of its scripts. It can keep to
  one site or to recent pages, and answer a question from a page it reads.
  Set `KEENABLE_API_KEY` to lift the keyless hourly limit. Exa, Parallel,
  Tavily and Jina Reader remain available as fallbacks.
  [Using skills](docs/guides/using-skills.md)

- **Run Alter Zero from Docker Hub** on Linux AMD64 and ARM64. The
  [Kali image](docs/guides/installation.md#run-it-in-a-kali-linux-container)
  includes the same executable as the Linux release archive for your CPU.
  Start it with `docker run` from your project folder. The examples use
  [host networking](docker/README.md#ports) so you can open development
  servers on `localhost`. Use `:latest` for the current stable release or
  pin a version. Compose and `docker/run.sh` also use the published image
  by default.
- **Terminal titles follow your conversation.** Tabs and windows show
  the thread and project, for example `Fix wrap bug | alter-zero`. The
  terminal shows up to 48 characters of the thread and 24 of the project. In
  `/settings`, choose **Terminal title** to show just the thread or leave
  the terminal title alone. [Settings](docs/guides/configuration.md#change-settings)
- **Herdr Desktop** shows the title in the Agents list and unnamed tabs.
  Starting a local session automatically adds the Crest SVG icon and
  an Alter Zero launcher to Herdr's **+** menu.
  Classic Herdr panes can show the same title in the optional
  `terminal_title` or `terminal_title_stripped` sidebar fields.
  [Working inside Herdr](docs/guides/configuration.md#working-inside-herdr)
- A [Linux idle RAM benchmark](docs/performance/memory.md#idle-ram-across-configured-coding-harnesses)
  comparing configured Alter Zero, Claude Code, Codex CLI and OpenCode sessions.
- **herdr-core shows what alter-zero is doing.** In a
  [herdr-core](https://herdr.dev/core) terminal, the runtime under the Herdr
  app, the app now reports its state with the OSC 7501 status escape that
  herdr-core reads, so `hc` lists it as `alter-zero` rather than the shell.
  It shows working while a turn or a subagent runs, blocked on a permission
  prompt or a question with what it asks, done when a turn finishes, idle
  after you interrupt or `/clear` one, and an error with the reason when a
  turn fails.
  The status is cleared when you quit. There is nothing to set up, and
  `ALTER_ZERO_HERDR=0` turns it off (`docs/cli/herdr.md`).

### Changed

- **A narrow footer cuts the path and branch in the middle.** The working
  directory keeps its root and its own name (`~/C…/alter-zero`), and the
  branch keeps its prefix and the suffix that tells it from its siblings
  (`feat/…footer`), where before the path lost its start and the branch its
  end. [The footer](docs/screen/footer.md)

### Fixed

- **A background agent or a running shell no longer breaks a conversation
  on Anthropic's API.** With an Anthropic API key and a Claude model from
  4.5 on, launching an agent, or leaving a shell session running, made the
  next request fail with `HTTP 400 … cannot be mixed with other content`,
  and every message after it failed the same way. The tools that follow up
  on agents and shells now ride every request on Anthropic, and a session
  that meets this error still steps around it
  (`docs/tools/tool-search.md`).
- Closing a terminal without sending SIGHUP no longer leaves Alter Zero
  running at full CPU on Unix. If the terminal disappears during a redraw,
  Alter Zero also stops shell commands before exiting.
- On Unix, pressing a key while resizing the terminal no longer leaves
  the key or the resize waiting for another input.
- A `/spinner` search with no matches stops animating. Background logs
  no longer redraw the prompt or shell list on every line.
- A frame that changes nothing on screen is no longer written to the
  terminal. Agents still streaming in the background after a turn sent
  dozens of these a second, which kept a tmux window marked active and
  could pull xterm back to the bottom while you read its scrollback.
- Long shell output containing multibyte characters no longer crashes
  the session when the output or completion notice is shortened.
- Ctrl+O and Ctrl+D now switch screens and paint the new view together
  on terminals that support synchronized updates. This prevents a flash
  of an empty overlay or an outdated prompt.
- A resize notification that leaves the terminal dimensions unchanged
  no longer freezes the startup mascot mid-animation.

## [0.23.0] - 2026-12-13

### Added

- **Big MCP servers no longer fill every request.** When your MCP servers'
  tool descriptions add up to more than 5% of the model's context window, or
  10,000 tokens if that is less, they stay out of the requests: the model
  sees each tool's name, grouped by server, and loads the few a task needs
  with one `toolsearch` call before calling them. With 133 tools that takes a
  request from about 22,000 tokens to about 4,300. A call that skips the
  search and leaves out an argument gets the tool's description back, and
  one that misspells a name gets the nearest names, so the next try fixes it;
  neither you nor auto mode's reviewer is asked about a call that can't run.
  On Anthropic's API with Claude 4.5 and later, and on OpenAI's Responses API
  or a ChatGPT sign-in with GPT-5.4 and later, the provider loads the tools
  itself and the model calls them directly; if the provider refuses that, the
  session falls back to the plain way and keeps going. There the
  built-in tools that only matter once another tool has run (`bashsend`
  after `bash`, `agentoutput` after `agent`, `imagegen` after its skill, and
  the like) also stay out until a result calls for them, about 900 tokens
  off every request even with no MCP server. Approval prompts, hooks and the
  transcript still see the real tool, and `/context` counts the names, the
  servers' under **MCP tools** and the built-in ones under **System tools**
  (`docs/tools/tool-search.md`). **Tool search** in `/settings`, or
  `ALTER_ZERO_TOOL_SEARCH`, sets it to `on` for every server or `off` for
  none. Type *show me tool search* in the offline demo to watch a search.
- **Alter Zero runs natively on Windows ARM64.** Releases include an ARM64 ZIP
  alongside x64. The same PowerShell installer chooses the native build even
  if you run it from an emulated shell.
- **`/worktree` works in a separate git worktree of the repository.** Carry
  the conversation on in a new worktree, or start a new one there, while your
  own checkout stays exactly as it was: the new worktree checks out the commit
  you're on with a detached HEAD, under `~/.alter-zero/worktrees`
  (`ALTER_ZERO_WORKTREES_DIR` moves it), and the session lands in the same
  subdirectory, with a note telling the model where it is now, which directory
  the conversation so far refers to, and to make a branch before committing on
  a detached HEAD. Your settings, permission rules, model choice and the
  skills, MCP servers and plugins you turned off stay those of the directory
  you started in. **Browse worktrees** lists every checkout of the repository
  with its branch, its changes and its newest conversation, to switch to,
  resume there, copy its path or remove; removing asks first and leaves git to
  refuse a worktree with uncommitted work. Esc, or quitting, cancels a
  worktree being made, hooks and all, and nothing they run can take over the
  terminal. The conversation you leave stays saved where it was
  (`docs/sessions/worktree.md`).
- **Archive conversations in `/resume`.** **Ctrl+A** takes the highlighted
  conversation out of the list by moving its file to
  `~/.alter-zero/sessions/archived/`, and the search line says which one
  went until your next key. The picker's new **Status** control
  lists the archived ones, where **Ctrl+A** puts one back and **Enter** puts
  it back and resumes it. A conversation that is open in another terminal
  stays where it is, and the picker says why.
- **`/archive` puts the conversation you're in away.** It asks first, with
  **No** highlighted, then archives the conversation and starts a new one, as
  `/clear` does: `/resume` lists the old one under **Archived**, where
  **Enter** puts it back and resumes it. While a turn runs, the question says
  that archiving stops it.
- **Read a conversation before you resume it.** **Ctrl+T** in `/resume` shows
  the highlighted conversation from start to finish, the way **Ctrl+O** shows
  the one you're in, opened where it left off. **Enter** resumes it, and
  **Esc** goes back to the list.
- **`az` starts Alter Zero.** The install script now adds `az` beside
  `alter-zero` in `~/.local/bin`, as a link to it, so both names start the
  same program and an update updates both. `az` is also the Azure CLI's
  command, so the script adds it only where nothing else answers to that
  name, and says so when it can't. If you install the Azure CLI later, the
  next install or update says which `az` runs, and how to give the name back.
  `--no-az` or `ALTER_ZERO_INSTALL_AZ=0` installs without it, or takes back
  the one it added. The Windows installer adds `az.exe` the same way, and
  `ALTER_ZERO_INSTALL_AZ=0` works there too; the container image has `az`
  as well. npm, the AUR packages, `cargo install` and an archive or ZIP you
  unpack yourself still install `alter-zero` alone; the installation guide
  shows how to add `az` there yourself (`docs/guides/installation.md`).
- **Ask Alter Zero about itself.** A new built-in skill, `alter-zero`, gives
  the agent what it knows about the app it runs in: who makes it, where its
  code and docs are, its commands, keys, options and files, and how to get
  help or support the project, with the Discord, GitHub Sponsors and Ko-fi
  links and the BTC, ETH and SOL addresses `/donate` shows. Ask how to resume
  a conversation or which key cycles the permission mode, and it answers from
  the guides of the version you run rather than from memory; ask how to
  update, and it first checks how your copy was installed. Ask it to report a
  bug and it gathers your version, OS and terminal, looks for an existing
  issue and drafts one, then gives you a link that opens GitHub's form filled
  in, for you to check and submit. It files nothing itself unless you ask, a
  headless run prints the draft and the link, and a security problem goes to
  the maintainer privately. `$alter-zero` loads it by name, and `/skills`
  turns it off.
- **The banner mascot makes an entrance.** When you open Alter Zero, the
  mascot arrives in its own way before it greets you. The crest rolls in as
  an egg, which cracks, and bursts out of it in a flash. The bloom pops like
  popcorn. The sprout grows from a seed in a time-lapse, with days and
  nights flickering past, then turns its stem to follow the sun. The twin's
  ears come up first and twitch before it hops out. The skitterer glitches
  in. The gem falls like a star and bursts into the stone. Each entrance
  takes a second or two. The mascot also makes its entrance when you switch
  to a worktree and when you choose it in `/mascot`, whose preview shows
  each one. `/clear` keeps the same session, so the mascot only greets. A
  key pressed during the entrance doesn't cut it short: the mascot turns to
  what you're typing once it has arrived. **Animate mascot** in `/settings`
  turns the entrance off along with the rest of the animation
  (`docs/screen/mascot-animation.md`).
- **The banner mascot knows more moves, and a few big ones.** The five
  mascots with eyes can now sneeze and play peekaboo, popping up with a
  boo. Most of them also shake themselves off like a wet dog, and some land
  a somersault in a ta-da. Each mascot has new moves of its own too: the
  crest waddles, the bloom tries to fly, the sprout sunbathes, the twin
  twirls its ears, the skitterer does push-ups and plays dead, and the gem
  catches the light like a prism. Once a round, about every three minutes,
  the mascot also makes each of its four to six **big moves**, on the scale
  of its entrance. The crest blasts off like a rocket, the bloom puffs up
  like a balloon until it pops, the sprout pogos off on its root, the twin
  flies off on its ears, the skitterer rolls away like a pill bug, and the
  gem shoots off as a star. One of each mascot's big moves replays its
  entrance (`docs/screen/mascot-animation.md`).

### Changed

- **A two-row footer, with your branch and a bar for the context.** The
  footer under the composer now takes two rows, each led by a mark. The top
  one, behind `◆`, names the model, its thinking level and speed tier and
  any background shells, and ends on a bar of how full the context window
  is, beside the counts and a whole percent (`▰▱▱▱▱▱▱▱ 18k/300k (6%)`); on a
  narrow terminal it drops the counts, then the bar, before it cuts anything
  else. The row under it, behind `▸`, names the directory and, inside a git
  checkout, the branch you're on (`▸ ~/repo ⎇ main`), with the permission
  mode at its end behind `⏵⏵` (`⏵⏵ auto`). The branch follows a switch you
  or the model make as soon as the command finishes, and one made in another
  terminal from your next message; a detached HEAD shows no branch
  (`docs/screen/footer.md`).
- **Your directory's name stands out in blue.** The footer and the banner
  used to show the whole working directory in green, the colour of a
  finished tool and of a line added in a diff. Now the folders above it are
  dim and the directory's own name is bold in blue (`~/src/` dim,
  `alter-zero` bold), and the footer's branch is dim too, so the name is what
  your eye lands on (`docs/screen/footer.md`).
- **Only the gem glows.** The other five banner mascots no longer light up
  from inside once a round. The light still crosses them in the sweep and
  the glints, they still glitter, and their entrances keep their light. A
  glow suits the gem, a stone that catches the light and holds it
  (`docs/screen/mascot-animation.md`).
- **The light that crosses the banner mascot is easy to see.** The sweep, the
  glints, the glow and the gem's sparkle used to lift the mascot toward the
  reply text, which under most dark themes is about as bright as the mascot's
  own cyan, so the light changed its hue and barely its brightness. It now
  lifts it toward white (each theme's own warm white where it has one, its
  darkest ink on the light Latte theme), and the sweep is broader and a little
  slower, so you can watch it cross.
- **A clearer `/resume` picker.** Each conversation still takes one line, how
  long ago it was updated (or started, sorted by **Created**) and then its
  title, or its first message when it has none, and the line names its
  directory when the list holds conversations from several. **Ctrl+O**
  switches to two lines per conversation, with the directory it ran in when
  that isn't this one or you list **All**, and the git branch it began on,
  under its title; the picker remembers that per directory. Inside a git checkout,
  the filter also offers **Repo**: the conversations from any directory of the
  repository and any of its worktrees. Filter and sort sit on their own row,
  the footer counts your place in the list, and the key hints say what **Esc**
  will do. **Ctrl+E** expands the
  highlighted conversation: its id, when it started and was last updated, its
  directory and branch, and the last few lines of the conversation. The search
  finds a conversation by its title as well as its first message, and also by
  its branch, the start of its id, or the part of its directory that sets it
  apart from the others listed,
  **Ctrl+P**/**Ctrl+N** move like **↑**/**↓**, **PgUp**/**PgDn** move by
  as many conversations as the screen shows, and **Esc** keeps your place
  when it clears a search. On a short terminal the picker gives up its
  spacing, and folds its key hints into one row, before the list loses a
  row. Conversations recorded before this release show no branch, and
  **Repo** lists them only if they ran inside the checkout you're in.

- **The conversation's title on the input box.** After each message you
  send, the model is asked on the side for a short title, and it shows on the
  box's top border as a lit chip, where an agent's view shows its name:
  `── Current world chess champion ─`. It usually appears before the reply
  starts, stays while the conversation stays on its subject, and changes when
  it moves on. A long title is cut short with `…`, and `/clear` or a rewind
  starts without one. The title is saved with the conversation, so
  `--continue`, `--resume` and `/resume` bring it back, and a copy made by
  `/fork` or continued in another worktree keeps it. `/resume` and
  `/worktree`'s **Browse worktrees** list each conversation under its title
  rather than its first message. A prompt that a
  `UserPromptSubmit` hook refuses is never sent for a title. Each title is a
  small extra request to the session's model, which GitHub Copilot never
  bills as a premium request: `ALTER_ZERO_THREAD_TITLE_MODEL` names a cheaper
  one from the same provider, and **Thread title** in `/settings` (or
  `ALTER_ZERO_THREAD_TITLE=0` for one run) turns titles off, `/resume`'s
  included. The offline
  demo titles its conversations too (`docs/screen/thread-title.md`).
- **Help and hints name the command you ran.** Run under another name, such
  as a link called `az`, the `--help` pages, usage errors, the `mcp` and
  `plugin` hints, `update`'s messages, the update card and the tips under
  the status line say `az` instead of `alter-zero`, as the exit hint
  already did, including through a link to the command an npm install
  puts on your `PATH`. On Windows the name leaves off `.exe`. `--version`
  still prints `alter-zero` and the version (`docs/cli/cli.md`).
- **A quote in a reply has a bar down its left edge.** A reply that quoted
  something with `>` showed the `>` on every row, in green over green text.
  Now a dim `▎` bar runs down the quote's left edge, through the blank line
  between two of its paragraphs, with one bar for each level when quotes
  nest, and the quote's text is in italic in the reply's own colour, with
  any emphasis in it set upright so it still stands out. A list, heading or
  code block inside a quote keeps its own look, and nothing moves: the bar
  takes the two columns `> ` did. `/copy` still copies the quote as
  markdown, `>` and all, while `/export` saves it as the screen shows it
  (`docs/rendering/markdown.md`).
- **The install script hatches.** On a terminal, the banner is now the
  progress: the crest rolls in as an egg beside the title and rocks while the
  archive downloads, beside a bar with the size, the speed and the time left
  (`2.1 of 9.4 MB · 3.6 MB/s · 3s left`), and says so when the download
  stalls. It cracks while the checksum is checked, and once Alter Zero is in
  place the crest bursts out and the banner settles on the result:
  `✔ Hatched in 4s · 9.4 MB · sha256 verified`, and where it went. A checksum
  that doesn't match, or any other failure, is told in the banner, and Ctrl+C
  leaves `✘ Cancelled — nothing was installed` and the terminal as it was.
  This replaces curl's plain `####… 100.0%` bar; with wget, which showed
  nothing, you see the same progress. In a pipe or a log, as in CI, the
  script writes one line per step instead, without colour; a terminal
  narrower than 60 columns gets the same lines, in colour. `NO_COLOR` turns
  the colours off and keeps the animation, and
  `ALTER_ZERO_MASCOT_ANIMATION=0` keeps the egg still.
  `alter-zero update` runs the same script
  (`docs/distribution/installer-hatching.md`).

### Fixed

- **Lower idle memory on Linux.** Checking the built-in skills at launch
  no longer pulls hundreds of kilobytes of unused sorting code into memory.
  Linux release binaries also group the specific JSON readers, vector
  builders and thread starters used at launch, leaving most unused copies
  off the startup pages (`docs/performance/text-layout.md`).

- **Smaller code transcripts.** Ctrl+O and Ctrl+D use less space for short
  highlighted tokens without dropping any output or changing how it looks
  (`docs/performance/memory.md`).

- **The composer no longer jumps when a command like `sleep 3` finishes.**
  The delayed Ctrl+B hint shares the command's existing row when it fits,
  instead of briefly adding a row just as the command exits.

- **The exit hint resumes in the directory the session ran in.** After a
  `-C` launch or a `/worktree` switch, the `Resume this session with:`
  command now includes `-C <dir>`, since `--resume` resumes wherever it is
  run and the shell is still where it was.

- **herdr brings a session back in the directory it ran in.** After `-C` or a
  `/worktree` switch, the resume command herdr keeps for the pane starts with
  `-C <dir>` too. A restore no longer resumes the conversation where the
  pane's shell is, where its edits would land in the wrong checkout
  (`docs/cli/herdr.md`).

- **Auto mode no longer spends your GitHub Copilot premium requests.** Each
  command auto mode checks is a small request of its own, and Copilot
  billed every one as a premium request, as if you had sent a message. They
  are now billed as the agent's own work, like its tool calls.

- **The install script explains a mistyped option.** An unknown option, or
  `--dir` or `--version` with nothing after it, stopped the script with
  `red: parameter not set`. It now says which option was wrong, and that
  nothing was installed.

- **`update` replaces the binary a link points to.** On macOS, run through
  a link in another directory, such as an `az` you linked by hand, it
  installed the release beside the link instead of over the binary.

- **Emphasis shows in a small heading.** A `###` to `######` heading in a
  reply is set in italic, so `*emphasis*` inside one looked like the rest of
  the heading. It now stands upright there.

- **`/resume` names only a branch git could have made.** The branch a
  conversation began on is read from the checkout's `HEAD` file, which
  anyone can write, and a name git never allows, such as one holding a
  control character, still showed in the picker. Such a name now counts as
  no branch, like a detached `HEAD`, in the picker and the footer alike
  (`docs/sessions/resume.md`).

## [0.22.0] - 2026-12-07

### Added

- **Native Windows builds.** Run the inline app or `-p` without WSL. The model
  and `!` composer use Windows PowerShell, with captured output, background
  wait/list/stop, and process-tree cleanup. Interactive child sessions remain
  Unix-only. GitHub releases include a Windows x64 ZIP with `alter-zero.exe`
  and a SHA-256 checksum in `SHA256SUMS`.

- **One-line install on Windows x64.** Run the `irm … | iex` command in
  PowerShell to verify the release ZIP and install `alter-zero.exe` in
  `%LOCALAPPDATA%\AlterZero\bin`. It updates your user `Path` and the current
  shell without administrator access or an execution policy change.

- **Guides for using Alter Zero.** `docs/guides/` walks through installing
  and updating, a first session, connecting each provider, everyday use,
  permissions, sessions, configuration, skills, subagents, hooks, MCP
  servers, plugins and headless runs, with a reference of every slash
  command, key and command-line option and a troubleshooting page. The
  README links each one from where it is relevant (`docs/guides/README.md`).

- **`/fork` continues in a copy of the conversation.** Try another direction
  without losing the one you're in: the conversation carries on under a new
  session id, with nothing on screen changing, and the original stays as it
  was at the fork, for `/resume` to bring back. The fork keeps the model, the
  task list and any shells or agents still running, and, with checkpoints on,
  a rewind in it can still restore your files to a turn before the fork. Each
  conversation gets its own copy of every pasted picture, so a rewind in one
  can't delete a picture the other still uses. The copy's session file names
  the conversation it was copied from, as a fork made from the open-elsewhere
  notice's `f` now does too (`docs/sessions/fork.md`).

- **A `fork` subagent starts with the whole conversation.** Every other agent
  starts fresh, so the main agent has to write out everything it needs. A fork
  is a copy of the main agent instead: it starts with the conversation so far,
  on the same model, instructions and tools, so a one-line direction is
  enough, and its report comes back like any agent's. Because its requests
  begin with the ones the main agent already sent, the provider's prompt cache
  covers what it inherits. A fork can't ask you questions, change the task
  list or launch agents of its own. `fork` is an agent file you can edit like
  the others, and an agent file of your own forks with `context: fork` in its
  header (`docs/agents/fork-agent.md`).

- **A conversation is open in one Alter Zero at a time.** Resuming one that
  was still running in another terminal (`-c`, `-r`, `/resume`) let both
  write the same session file, so a rewind in one could drop the other's
  turns, and both restored its checkpoint into the same files. Now it opens
  read-only, with *This conversation is open in another app* in the
  composer's place. Press **r** to take it over once it is closed there,
  **f** to fork it into a conversation of your own, **n** to start a new one,
  **Esc** to pick another, or **q** to quit. A message given with `-c` waits
  in the composer until the conversation is yours, and a headless `-p` run
  exits 1 instead, naming the conversation's id
  (`docs/sessions/session-lock.md`).

### Changed

- **Browse skills by what they do.** The `/skills` menu shows the highlighted
  skill's description and the `$name` to use in a message. Wide terminals
  show the preview beside the list. Narrow ones stack it below. The search
  field shows that you can filter by name or description, and the footer
  tells you when Esc clears the search and when it closes the menu.

### Fixed

- **Faster startup.** Every launch in a project directory ran `git
  --version` to learn whether checkpoints could work, with checkpoints on or
  off. It now looks for `git` on `PATH` instead, and runs it only when
  checkpoints are on, which brings the first frame about 2 ms sooner. The
  model's backend now builds its tool set once, the first time it is needed,
  instead of once for every kind of tool attached to it before the first
  frame: about 1 ms off each launch with a model configured, and 0.4 ms off
  every `/model` switch. A launch reads `providers.toml` once instead of
  three times. The input history is read on a thread while the session
  starts instead of before it, so a long one, ten thousand entries, no
  longer holds the first frame back by about 4 ms. The built-in skills and
  agent types each launch keeps current are compared with the binary's own
  copies instead of hashed, another 0.4 ms. And a checkpoint snapshot no
  longer starts a `git maintenance` process that has nothing to do, about
  2 ms off each launch with checkpoints on and off every turn's snapshot
  (`docs/performance/startup.md`).

- **Much less CPU while the app waits on you.** Left at a permission prompt
  it took 7% of a core for as long as the prompt stayed open; at a question,
  with finished agents on the roster, in an agent's session view or in the ↓
  shell manager it redrew an unchanged screen about thirty times a second; a
  silent background shell was checked fifty times a second; while a
  subagent's permission prompt waited, the lead checked on its agents thirty
  times a second; and an open `/model` picker redrew every ten seconds. A
  still screen now draws nothing and wakes nothing until something on it
  changes, a thread waiting on you or on its agents sleeps until there is
  news, and a background shell that has been quiet for a while is checked
  once a second (`docs/performance/idle-cpu.md`).

## [0.21.0] - 2026-11-30

### Added

- **`/effort` sets how much the model thinks, on a slider.** The new command
  lays out every thinking level the active model takes, lowest to highest:
  **←/→** move the knob, **d** takes it back to the model's default,
  **Enter** confirms, **Esc** cancels. Under the
  track it says what the level is for — in the provider's own words where
  the model's listing describes its levels, as ChatGPT's does — and marks
  the level the provider calls the model's default and the one the session
  is running. It works while a turn is running; the new level applies from
  your next message. Ctrl+T still cycles the same levels one step at a time,
  and both now confirm with the level's description where the provider gives
  one, such as `Thinking: high — Greater reasoning depth for complex
  problems`. On a model with no thinking, `/effort` says so and opens
  nothing (`docs/effort.md`).

- **Image generation uses Images 2.6 and can edit the newest images in the
  conversation.** The `imagegen` tool now asks for OpenAI's newest image
  model, `gpt-image-2.6-sunburst`.
  - With `num_last_images_to_include` it edits, or takes as references, the
    newest 1 to 5 images in the conversation: the way to name a picture that
    has no file, such as one an MCP tool returned. They go up as the
    conversation holds them, oldest first. A call names its images this way
    or by `referenced_image_paths`, never both, and one asking for more
    images than the conversation holds is refused before anything is sent.
  - If the image backend does not take `gpt-image-2.6-sunburst` yet, the
    image is made with `gpt-image-2` instead. The image's cell says so on a
    dim row, `Made with gpt-image-2 (Images 2.6 not available)`, and the
    model is told too. Nothing is billed for the refused request, nothing
    more is sent if you press Esc meanwhile, and if `gpt-image-2` fails too
    the error gives both answers.
  - `ALTER_ZERO_IMAGEGEN_MODEL` names another image model for a run, such as
    `gpt-image-2.6-flare` for speed (`docs/imagegen.md`).

- **Sign in with an xAI account to use Grok on your SuperGrok subscription.**
  `/login` → **Sign in with an account** → **xAI Grok** shows a one-time
  code beside a link that already has the code filled in. Open the link and
  approve the code, from any device, so this also works over SSH. `/model`
  then lists the Grok models xAI's API offers your account, each with its
  context window, whether it reads images, and the reasoning levels **Ctrl+T**
  cycles. On grok-4.3, which can stop reasoning, that includes Off. Tool
  schema keywords xAI's API refuses, such as an MCP server's `format` or
  `pattern`, are left out of what is sent, so one such server can't fail
  every request. A refusal says what to do: no active subscription, credits
  used up, or a sign-in to renew, and an account whose plan lists no models
  says so in `/model` rather than showing an empty list. A server error or a
  rate limit while you approve the code doesn't end the sign-in: it keeps
  waiting for your approval. Several sessions can use the sign-in at once:
  when one renews it, the others pick up the new token instead of being
  signed out, and a sign-in kept under a variable your own `providers.toml`
  renames stays there. This is an unofficial route, as xAI
  documents no sign-in for other apps, so it may stop working without notice
  (`docs/xai.md`).

### Changed

- **Shell commands fold into the collapsed tool line, and say what they are
  for while they run.** With **Verbose output** off, the default, a `bash`
  command no longer gets a cell of its own with three rows of output. It
  joins the collapsed line beside the reads and searches. While it runs, the
  line shows the model's own description of the command over the command
  itself, `● Run the setup wizard… (ctrl+o to expand)` over
  `⎿ $ ./configure.sh`, with its clock once it has run two seconds. Once the
  run is over the line reads `Ran 2 shell commands, read 3 files (ctrl+o to
  expand)`.
  - `bashsend`, `bashwait`, `bashkill` and `bashlist` fold in too, as `typed
    into 1 session`, `waited on 1 session`, `stopped 1 session` and `listed
    the running sessions`. Each session counts once. Their row names the
    session by its command, such as `$ ./configure.sh ← y⏎`, and a listing's
    row says what it found, such as `2 sessions running`. An answer to a
    session started in the same run, or a wait on it, keeps that command's
    description; a stop does not, since it ends what the description
    describes.
  - Type *run some shell commands* in the offline demo to watch it.
  - A long command, such as a heredoc that writes a whole file, shows its
    first two lines on the row, cut with `…`, as a command's own cell does.
    Ctrl+O shows all of it.
  - A command that exits with an error is counted, in the line's own dim,
    `Ran 3 shell commands · 1 errored`. The row says how a command ended when
    it did not simply finish: `(exit 101)`, `(waiting for input)`,
    `(waiting for a password)`, `(still running)`.
  - A command started in the background, moved there with **Ctrl+B**, or
    refused keeps its own cell. Ctrl+O still shows every call whole, and
    turning **Verbose output** on in `/settings` brings back a cell per call
    with its live output (`docs/tool-groups.md`).

- **MCP calls fold into the collapsed tool line too.** With **Verbose
  output** off, the default, a call to an MCP server's tool no longer leaves
  a `Called Deepwiki (ctrl+o to expand)` line of its own between the reads
  and commands around it. It joins their collapsed line, which names the
  servers called and how many calls there were: `Called Deepwiki 2 times,
  read 3 files (ctrl+o to expand)`. While a call runs, the line's row shows
  the call the way its permission prompt does, `⎿ Deepwiki -
  ask_question(repoName: "…")`, with its clock once it has run two seconds.
  - A call the server answered with an error is counted, `Called Deepwiki 2
    times · 1 errored`, and its row says `(errored)`. A call that never ran,
    because it was refused or cut short with Esc, keeps its own red cell.
  - A parallel batch of MCP calls is the same line, counting the whole
    batch from the start. A permission prompt about one of its calls keeps
    the line open above it, with the calls still waiting shown as one
    `● Calling Deepwiki 2 times…` cell.
  - Ctrl+O still shows every call whole, and **Verbose output** brings back
    a `Called Deepwiki` line per call (`docs/tool-groups.md`).

- **The file tools name their file `file_path`, as Claude Code's do.**
  `read`, `write` and `edit` now take the file as `file_path` instead of
  `path`, so a model trained on Claude Code's tools sends the name it
  expects, and a hook written for Claude Code reads `tool_input.file_path`
  here too. **A hook of your own that reads `tool_input.path` needs the new
  name.** A model that still sends `path` is not refused: a resumed
  conversation replays calls made with it, and they keep working
  (`docs/tools.md`).

- **A model you pick starts at its provider's own default thinking level.**
  It used to start at `medium` whenever the model offered it. Where a
  model's listing names a default (OpenRouter, ChatGPT, xAI and Venice do,
  and Antigravity for the model its own agent starts on), a fresh
  `/model` pick now starts there instead: a model its provider runs at
  `high` starts at `high`, and one it runs at `minimal` starts at
  `minimal`. A model its provider says does not think unless asked starts
  at `off`: a default of `none`, or OpenRouter's `default_enabled: false`
  (`anthropic/claude-opus-4.8`, `openai/gpt-5.4`, `deepseek/deepseek-v3.2`).
  Models whose listing names no default still start at `medium`, and a
  level you chose yourself is kept.

- **Venice models offer their own thinking levels and start at their own
  default.** Every effort-capable Venice model used to get `low`, `medium`
  and `high`. Venice lists each model's levels, so those are what Ctrl+T and
  `/effort` offer now, `xhigh` and `max` included where a model takes them,
  and `medium` left out where it does not. A model starts at the level
  Venice names as its default. This applies through the Agent Zero API too.

- **A long turn compacts while it runs, without stopping.** Compaction used
  to wait until a turn ended, so one long task (twenty rounds of file reads
  and test logs) could fill the model's context window and end on the
  provider's error before compaction ever started. Now, once the context
  passes a start line, a summary of the conversation is written in the
  background while the agent keeps working, shown as a dim `Compacting in the
  background` row under the status line. It is swapped in at the next step
  once the context reaches its ceiling, 85% of a 200k window. The agent only
  waits, under a `Compacting…` status, when the summary isn't written by
  then.
  - Everything since the summary started stays word for word: the last tool
    outputs, a test log's failures included, are not summarized away.
  - Between turns there is no blocking `Compacting…` turn any more: the
    summary is written in the background, and a message you send meanwhile
    goes out at once.
  - The `● Context compacted` line now ends in `· background` and shows the
    size of the context at the moment it was replaced. A failed summary
    shows an error toast, and after two failures none is tried again until
    a compaction lands.
  - Subagents compact the same way. A subagent that outgrew its model's
    context window used to end on the provider's error (and on Ollama
    silently lost its task). Now it summarizes its own conversation in the
    background, swaps the summary in at its own ceiling and finishes. Its
    session view shows the `Compacting…` wait and the `Context compacted`
    line like the main one does.
  - **Auto compact** in `/settings` still turns all of it off, and `/compact`
    by hand works as before.
- **The compaction summary is written from the conversation alone.**
  `/compact` and auto-compact used to send the summarizer the agent's own
  system prompt and the `<system-reminder>` that carries your AGENTS.md, so
  the summary could restate instructions every request re-sends anyway, and
  the persona could pull the summarizer into carrying on the task. It now
  gets a short system prompt of its own and the conversation, with no
  `<system-reminder>` of any kind: not AGENTS.md, not the skill and agent
  listings, not a hook's added context. AGENTS.md and the listings still ride
  every request after the compaction, as before. A SessionStart or
  UserPromptSubmit hook's added context, which no request sends again, is now
  kept word for word beside your messages, where it used to survive only if
  the summary repeated it.

- **Long sessions take about half the memory.** In a twelve-turn session of
  large command outputs, big file reads, edits, writes and long replies,
  measured with the new `scripts/stress_mem.py`, the app's peak went from
  124 MB to 60 MB, and what it holds after a `/clear` from 65 MB to 32 MB.
  - Opening Ctrl+D took 40 MB on that session and now takes 8 MB: its view
    of the context is kept the compact way the Ctrl+O transcript is.
  - Resizing the terminal, `/clear`, a rewind and `--resume` no longer build
    the whole conversation's screen at once to redraw it, which cost up to
    96 MB on a wide terminal each time, even with a picture in the
    conversation, and they render only the part of a long conversation they
    redraw. A subagent's session view no longer copies its conversation to
    redraw it.
  - Each turn grows the app less: the conversation's text is shared between
    the copies a request makes instead of copied every round, and the
    transcript's bookkeeping for each row takes half the space it did.
  - `read` of a few lines of a huge file costs those lines, not the file: 50
    lines at the end of a 90 MB log took 90 MB.
  - Resuming a long conversation reads its file once instead of four times,
    the `/resume` list reads only the start of each file, and launching reads
    your input history once instead of holding it three times over.
  - `/export` of a long conversation takes a tenth of the memory it did:
    85 MB to 9 MB for a 3 MB transcript.
  - A lifecycle hook on one event no longer makes every other event build
    its payload: a single `Stop` hook made an 8.9 MB `write` cost 30 MB.
  - A large MCP tool result costs 40% less on its way in.
  - `read` of an image too large to send no longer reads the file to say
    so: a 128 MB photo took 128 MB.
  - A long streaming reply keeps a fifth of the memory it did while it
    streams.
  - A session at rest is about 2.5 MB smaller on Linux (12.6 MB to 10.0 MB
    for a signed-in session of a release build): the functions it runs at
    startup are laid out side by side again, a list that had fallen behind
    several recent features (`docs/text-layout.md`).

### Fixed

- **A file cut off at the model's output limit is no longer half-handled.**
  When a provider stops a reply at its output token limit in the middle of a
  `write`, nothing was ever going to be written, but what happened next
  depended on the provider:
  - On ChatGPT and xAI (the Responses API), the half-written file's cell
    stayed on screen, frozen, and the model's next `write` was drawn into it:
    its file streamed unseen under the old one's lines. That cell now goes
    when its round ends. The model was also told to "continue directly from
    where it stopped", which some models took as "paste the rest of the file
    into the reply". It is now told the call never ran and to write the file
    in parts.
  - On OpenRouter and the other Chat Completions providers, and on
    Anthropic's API, the cut call ran with half its arguments and failed with
    `EOF while parsing a string`. It now never runs: its cell says
    `Cut off at the output token limit · never ran` under the file's name, and
    the model is told the same as above.
  - A model whose calls keep getting cut off stops after two more tries with
    the usual output-limit error, instead of trying for as long as it likes
    (`docs/unfinished-replies.md`).

- **A file the agent writes contents-first says its path is still to come.**
  Some models write a file's contents before its path, so the whole file
  streamed into its cell under a bare `● Write`, which looked like a call
  with no file at all. The header now keeps its parentheses and reads
  `● Write(waiting for path…)` until the path arrives, then names the file
  as before (`docs/write-streaming.md`).

- **Re-reading a model's capabilities at startup no longer resets your
  thinking level.** The app checks a saved model's listing again when an
  update has something new to remember about it. That check used to put the
  thinking level back to the model's default; it now keeps the level you
  chose wherever the model still offers it. And when the provider's list no
  longer names the model at all, the app keeps what it knew, where it used
  to drop the model's thinking levels and its context gauge
  (`docs/effort.md`).

- **Two sessions saving a key at the same moment no longer undo each
  other.** API keys and sign-in tokens are kept in one file,
  `~/.alter-zero/.env`, rewritten whole on each save. A save in one terminal
  could land between another session's read and write of that file, and the
  other session's write then put back what was there before: a key you had
  just saved was gone, or a renewed sign-in token was replaced by the spent
  one and the next launch asked you to sign in again. Each save now waits for
  the other to finish (`docs/llm.md`).

- **A pasted-key xAI provider handles MCP tools that use `format` or
  `pattern`.** A tool schema's `format` keyword can make xAI fail or hang a
  request, and a `pattern` it can't compile is refused outright, so one MCP
  server with such a tool can make every request fail. Requests to xAI's API left
  those keywords out only on the Responses API. They now do on Chat
  Completions too, which an `xai` block in your own `providers.toml` uses by
  default (`docs/xai.md`).

- **Agent Zero API** now sends chat completions to `https://llm.agent-zero.ai/v1`.
  The model list still comes directly from Venice.

- **`/copy` and `/export` reach your clipboard from tmux on a remote
  server.** Run inside tmux on a VPS over SSH, `/copy` said `Copied last
  message to clipboard` while nothing reached the clipboard of the machine
  you were typing on. `/export`'s clipboard row and every page that copies
  something (`/donate`, `/sponsor`, `/discord`, the `/login` code, `/mcp`,
  `/secrets`, `/usage`) did the same. With no clipboard on the server, the
  copy fell back to an OSC 52 escape, and tmux's default
  `set-clipboard external` drops one sent by an application.
  - Inside tmux the text now goes into tmux's own buffer, and tmux sends it
    on to your terminal: `tmux load-buffer -w`, which tmux's defaults let
    through. A long conversation from `/export` goes through whole.
  - A tmux older than 3.2 gets the escape wrapped in tmux's passthrough,
    then once more bare.
  - Inside tmux or GNU screen, and over SSH, the copy now reaches your
    terminal even when the machine's own clipboard took it, since that
    clipboard may be the server's.
  - Your terminal must accept OSC 52, and tmux must know it can. tmux
    assumes so for `xterm*` terminal types; for another, add
    `set -as terminal-features ',<TERM>:clipboard'` to your `~/.tmux.conf`
    (`docs/copy.md`).

- **A compaction keeps its whole summary when a request is retried.** A
  summary that ran past the model's output limit goes on in a second
  request. When that request was retried, after a dropped connection or a
  busy provider's `429` or `503`, the retry also threw away what the first
  request had written. The compaction (`/compact`, or the automatic one
  once the context window fills, `-p` runs included) then put only the
  summary's ending in place of the conversation. A retry now takes back
  only what its own failed request streamed (`docs/offline.md`).

- **A retry after a mid-reply `/clear` takes back the whole failed
  attempt.** A `/clear` pressed while a reply streamed could leave the
  retry's bookkeeping pointing into the cleared conversation. If the next
  turn's connection then dropped, the retry kept the thought the failed
  attempt had shown, next to the one the retried reply showed
  (`docs/offline.md`).

- **A command that prints without end no longer takes the app down.** A
  command printing faster than the app could take in its output, such as
  `yes` or a `cat` of a big file, had its output queued without bound, and
  the queue kept the app from noticing the command's time was up: an endless
  one was never stopped, and the app grew until the system killed it. A
  command now waits for the app to catch up, as it would in a terminal, and
  stops when its time is up (`docs/memory.md`).

- **An MCP server that logs while you are idle no longer grows the app's
  memory.** Every notification a server sent between tool calls was kept
  for good: 200,000 log lines took 40 MB. They are now read and let go.

- **`read` of a file with no end stops at Esc.** `read` of `/dev/zero` or a
  similar file used to fill memory until the system killed the app; it now
  reads in bounded memory, and Esc stops it.

- **An MCP server streaming one event without end no longer grows the app's
  memory.** An event's data is now held to the 16 MiB a message may be, and
  a sign-in server's answer to 64 KiB.

- **A conversation or the input history is never left cut off by a
  rewrite.** Closing the app while it rewrote a conversation after a rewind,
  or compacted the input history at launch, could leave the file partly
  written. Both are now written beside the file and put in its place once
  whole.

## [0.20.0] - 2026-11-23

### Added

- **Image generation with your ChatGPT sign-in, whatever model you use.**
  Signed in with ChatGPT Codex (`/login`), every session is offered the
  `imagegen` tool, Codex's built-in image tool. It makes or edits an image
  with OpenAI's `gpt-image-2` on your ChatGPT plan, so a Claude, OpenRouter
  or local model can make one with no OpenAI API key.
  - Each image is saved to `~/.alter-zero/generated_images/<session>/` and
    drawn under its cell.
  - It is shown to the model, so a follow-up edit can see what it is
    changing. An edit names the images to change by their paths. A picture
    too large for the model's provider to take is sent as a smaller copy,
    kept beside it, so a resumed conversation still works.
  - A new built-in `imagegen` skill, Codex's own, teaches the model when a
    bitmap is the right answer, how to prompt for one, and where the file
    belongs in your project. It is listed only while the tool is offered.
  - A `/settings` **Image generation** row turns both off for a directory.
    Without a ChatGPT sign-in it is unavailable and says how to sign in.
    Signing in mid-session turns both on at once, and
    `ALTER_ZERO_IMAGEGEN=0` starts a run with the row off
    (`docs/imagegen.md`).

- **Built-in skills and agent types update with each release.** The
  built-in skills (`skill-creator`, `jina-reader`, `web-search`, `yt-dlp`,
  `flaredantic`, `imagegen`) and agent types (`general-purpose`, `explore`) are written
  into `~/.alter-zero` as files you can edit, and until now a file already
  there was never touched again: a release that improved one reached new
  installs only, unless you deleted the folder. Each launch now brings a
  built-in you have not edited up to this release's version — the binary
  carries the hash of every version it has ever shipped, so a copy one of
  them wrote is told apart from yours — and says so in one line. A file you
  edited is never written over: when a release changes it, its new version
  is saved beside yours as `<file>.new`, once, and a card under the banner
  names it, so you can merge what you want or delete your copy to take the
  new one. A `.new` you have started merging into is never written over, and
  the offer waits for a launch that can show you the card: a `-p` run makes
  none, and a launch that opens on the `/resume` picker shows it once the
  conversation is loaded. A file a release stops shipping is removed, unless
  you edited a file of that skill. Installs from earlier releases are
  recognised on their first launch of this one (`docs/builtin-updates.md`).

- **Skills in `.agents/skills`, where Codex keeps them.** Skills are now
  found in `~/.agents/skills` and in a project's `.agents/skills`, beside
  `.alter-zero/skills` and `.claude/skills`, so a repository or a home folder
  set up for Codex offers its skills here unchanged. Every directory from the
  working directory up to the project root is now searched, nearest first,
  for all three skill directories and for agent definitions in
  `.alter-zero/agents`. A session started deep inside a monorepo package
  therefore still finds the package's skills and agents, where before only
  the starting directory and the repository root were read. Within one
  directory `.alter-zero/skills` comes first, then `.agents/skills`, then
  `.claude/skills`, and a project's skill still shadows a personal one of the
  same name. Started in your home folder, `/skills` no longer lists each
  directory twice. The built-in `skill-creator` skill names the new folders,
  and a copy you have not edited is brought up to date like every other
  built-in (`docs/agents-dir.md`, `docs/skills.md`, `docs/subagents.md`).

- **Plugin marketplaces found in `.agents/plugins`, as Codex finds them.**
  `/plugins` now lists a marketplace you never added when its catalog is in
  `~/.agents/plugins/marketplace.json` (where Codex keeps your personal
  marketplace) or in your project: the working directory's
  `.agents/plugins/marketplace.json`, or the project root's when the working
  directory has none. Claude Code's `.claude-plugin/marketplace.json` is found
  in the same places. Each gets a tab of its own after the marketplaces you
  added, saying where it was found, and `alter-zero plugin list --available`
  and `plugin marketplace list` show it too. Nothing it offers is installed
  until you install it. Installing a plugin adds the marketplace, as
  `plugin marketplace add` would, so the plugin keeps loading from the
  project's directory. A marketplace you added keeps its name over one found
  in your home folder, and that one over the project's, so a checkout can
  never take over a marketplace you installed from. A found catalog that
  can't be used (it will not parse, or its name is taken or reserved) still
  shows under "this project" with the reason (`docs/agents-dir.md`,
  `docs/plugins.md`).

- **`/mcp` asks for an OAuth client when a sign-in needs one.** Some
  sign-in providers register no apps by themselves — Google's, for its MCP
  servers — so signing in takes an OAuth client you create with the
  provider. That client could only be written into `mcp.json` or passed to
  `alter-zero mcp add --client-id … --client-secret`, and pressing
  **Authenticate** without one ended on a one-line error naming config keys.
  The page now turns into a form of facts and fields: the issuer, as the
  server's metadata names it, the server's own documentation link when its
  metadata gives one, and the redirect URI to register with the client (it
  follows the callback port as you change it), over
  the client ID and its secret, which is only ever drawn as dots. The same
  form appears when a provider refuses to register the app. What you enter
  is kept with the server's tokens — owner-only, never written to a config
  file, and only ever presented to the provider it was entered for — so it
  works alike for a server from your own file, a project's or a plugin's,
  and it outranks a client the server's entry names (`oauth.clientId`): a
  client shipped in a project's or a plugin's file can be replaced without
  editing that file. If the provider turns the client away, the form comes
  back with what you entered and the provider's own reason, rather than an
  error to start over from, and no longer offers the refused secret as
  kept. A server's page names the client it signs in with and offers
  **Change OAuth client** and, for a client entered there, **Forget OAuth
  client**. Change looks up the server's sign-in provider before its form
  opens, works over an entry's own client too, and always shows the
  redirect URI the next sign-in sends: left as it was, the entry's client
  and its registered callback URL stay in effect. Saving a different
  client removes the login made as the old one, and the ID and port
  fields edit anywhere along the line.
  `alter-zero mcp get` names the client in effect and where it comes from,
  and `alter-zero mcp add --client-id` forgets a client entered in `/mcp`
  for the same address and says so (`docs/mcp.md`, `docs/mcp-cli.md`).

- **MCP entries written the way codex writes them.** An entry's `oauth`
  block is read under codex's snake_case keys too (`client_id`,
  `client_secret`, `callback_port`, `callback_url`), `scopes` may sit at the
  top of the entry, and `"type": "streamable_http"` is `http` — in your own
  `mcp.json`, a project's and a plugin's alike. A client ID or secret left
  as a template slot such as `<GMAIL_PUBLIC_CLIENT_ID>` counts as not given,
  so a codex plugin's Gmail, Calendar or Drive server asks for an OAuth
  client in `/mcp` on the entry's callback port and signs in with the
  entry's scopes. `callbackUrl` names the exact redirect URI an entry's own
  client registered; it is sent as written and the callback is answered on
  its path. A server you already approved in the startup review whose entry
  carries any of these keys is asked about once more, since the keys now
  change what it signs in with (`docs/mcp.md`).

- **Plugins: `/plugins` and `alter-zero plugin`.** Add a marketplace — a
  GitHub `owner/repo`, any git URL, or a directory — and install the plugins
  it lists: Agent Plugins (agent-plugins.org), Claude Code plugins and Codex
  plugins all install the same way. A plugin's skills and commands become
  skills named `plugin:skill` (a `$plugin:skill` mention loads one), its
  agents become subagent types, and its hooks and MCP servers join yours — its
  servers under Claude Code's names, `mcp__plugin_<plugin>_<server>__…`, so a
  plugin written for Claude Code finds its own tools. Hooks and servers are
  code that runs, so nothing of them runs until you have trusted it:
  installing one opens the same review the startup review shows for a
  project's hooks and servers, with the commands on screen first. The page is
  Codex's: tabs for every plugin, the installed ones, each marketplace and
  `+ Add`, where Claude Code's and Codex's official marketplaces are one Enter
  away and `Add a marketplace…` takes any owner/repo, git URL or directory; a
  search; a page per plugin saying first whether it is on and then exactly
  what it adds, warning before you install one that may run code; and Space
  to turn a plugin on or off for the directory you are in. The page never
  moves under you: it says nothing about what went right — the rows show it —
  neither a toggle nor moving through the list resizes it, and a narrow
  terminal cuts a long name before a description. A marketplace kept in a
  directory has its plugins load in place, so editing one needs no reinstall.
  Updates are something you ask for: `Update` on a plugin's page, Ctrl+U on a
  marketplace's tab, or `alter-zero plugin update`, which reinstalls the
  plugins their marketplace has a newer copy of. Everything is kept under
  `~/.alter-zero/plugins/` and `plugins.json`; `ALTER_ZERO_PLUGINS=0` loads no
  plugin for a run (`docs/plugins.md`).

- **`--system-prompt` and `--append-system-prompt` set the system prompt
  for a run.** `alter-zero --append-system-prompt "Answer in French."`
  keeps the built-in prompt and adds to it, and `--system-prompt "…"`
  replaces it. Each has a `-file` form that reads the text from a file
  (`--system-prompt-file`, `--append-system-prompt-file`), and all four
  work in the interface and with `-p`. A replaced prompt still gets the
  environment block, so the agent knows the date, the system, the user and
  the directory it runs in. Until now the only way in was the
  `ALTER_ZERO_SYSTEM_PROMPT` variable, which replaces the prompt and cannot
  add to it; the new flag outranks it (`docs/system-prompt.md`).

- **`/model` opens on the lists it already has, and Ctrl+R refreshes
  them.** The picker used to ask every configured provider for its model
  list on every open, so each one began on `Loading models…`, for a second
  or more with a few providers configured. Each provider's list is now kept
  in `~/.alter-zero/model-cache/` and shown at once. A list under an hour
  old is used as it is, with no request at all. An older list is still
  shown at once while it is fetched again behind the rows (`refreshing…`).
  A server you run yourself (Ollama, LM Studio) is always asked again, so a
  model you just pulled still appears. Ctrl+R in the picker asks every
  provider again (not a plain `r`, which still types into the search, as in
  `deepseek-r1`). The counter says how old the lists on screen are
  (`updated 2h ago`), keeping itself current while the picker sits open,
  and a refresh that fails keeps the rows it could not refresh, noted in
  amber as `not refreshed` rather than `unavailable`. A list still arriving
  when you close the picker is kept when it lands, and reopening the picker
  meanwhile waits for it rather than asking again. Saving a key or signing
  in again through `/login` drops that provider's kept list, and any list
  still being fetched with the old key, since another account can list
  other models (`docs/model-cache.md`).

- **`/sponsor` shows where to sponsor the developer.** The page lists the
  GitHub Sponsors link and a contact email, each in a box you can click
  where your terminal follows links, or copy with Enter (`docs/sponsor.md`).

- **`/discord` shows the invite to the community server.** The page offers
  the Alter Zero Discord invite in a box you can click where your terminal
  follows links, or copy with Enter. The invite is built into the app, so
  nothing on disk can change where it points (`docs/discord.md`).

- **Ctrl+O keeps the command you are reading on screen.** The transcript
  shows every tool call's whole output, so one long `cargo test` or file
  read runs to hundreds of rows, and halfway down nothing said which
  command printed them. Scrolled into a cell, the transcript now pins that
  cell's header over its top rows, the way Ctrl+D pins the message you are
  reading: `● Bash(cargo test …)` above a test run, `! seq 1 500` above a
  shell command's output, `● Agent(…)` above an agent's prompt and answer.
  A command that wraps keeps both rows, and a longer one is cut with `…`.
  While a command is still running, the pin names it above its live output.
  ←/→ now step to the previous or next entry, opening it at the top, as in
  Ctrl+D. During Esc-Esc's message preview they still step between your
  messages. Inside an agent's session view the title names the agent
  (`docs/transcript-navigation.md`).

- **The banner mascot moves while the conversation is empty.** On a fresh
  screen — at launch, and again after `/clear` — the mascot is alive: a
  light sweeps it as the screen opens, it shows its own move, and it
  blinks; from there it does something every few seconds, in an order that
  differs every session. Each of the six knows thirty moves and more: it
  blinks, glances, winks, stares, crosses its eyes and daydreams; it
  bounces, wiggles, dances and peeks to one side, the whole creature moving
  half a cell; it waves and winks, cheers with its arms (petals, ears)
  thrown up, and pumps them one after the other; it does tricks —
  ducks out of sight below its block and peeks back over the edge, turns a
  somersault or a cartwheel; it catches the light — a glint from either
  side, a glow that swells through it and fades, a glitter of twinkling
  cells; and it has moves of its own — the crest
  flares, ripples and ducks its frill, the bloom flutters, swells and
  wobbles, the sprout sways and unfurls its leaves, the twin flicks, splays
  and droops its ears, the skiter skitters, stretches its six legs and
  puffs itself up to the edges of its block,
  and the gem, which has no eyes, sparkles at every corner, turns its facet,
  spins edge-on, flashes, and sets like a sun to rise glowing. The moves
  are dealt like a deck rather than rolled, so the mascot
  gets through everything it knows before it repeats itself and never does
  the same thing twice running. While the first message is typed it
  **watches**: its eyes turn to the text — to its right, where the line
  runs, never to the screen's left edge —
  and a few seconds after the last keystroke it goes back to its own moves.
  Leave it alone for three quarters of a minute and it **naps**: its eyes
  grow heavy and close to two thin lines, its head goes down, and it
  sleeps there, still — a `z`, then a `Z`, beside it is all that moves.
  It wakes by itself after the better
  part of a minute, stretches, and plays again — and after five minutes
  alone it sleeps until you are back. **Any key wakes it with a start** — a
  `!`, and it is wide awake — before it turns to what you are typing.
  It stops the moment the first message is
  sent: the banner above a conversation always stands still, and so does
  the one in the Ctrl+O transcript and in an export. The `/mascot` picker's
  preview moves too, each mascot greeting as the highlight lands on it, so
  one can be chosen for how it behaves — and the one you choose greets from
  the banner.
  An idle screen stays cheap: a blink rewrites two cells, nothing is
  written between moves, and the app's memory is what it was — the same
  with the animation off and once a conversation starts, a few pages more
  while the mascot moves. Turn it off with the new **Animate mascot** row in
  `/settings` (saved per directory) or `ALTER_ZERO_MASCOT_ANIMATION=0`.

### Changed

- **A session at rest takes about 40% less memory on Linux.** Most of
  what an idle session kept in memory was the app's own code, and it ran
  only a small part of it: the rest was resident because the linker had
  scattered the functions a session runs across the whole binary, and
  memory is held by the page. Release builds now place the functions an
  idle session runs side by side. The installed binary, signed in to a
  provider and sitting at its prompt, takes about 8.02 MB where
  the same binary laid out the old way takes 13.96 MB
  (8.90 MB against 15.86 MB once it has been read
  back from disk, as after a reboot), and the figure no longer moves by a
  megabyte when unrelated code is added. Nothing else about the binary
  changes: the same code, in a different order. macOS builds are laid out
  as before. Building from source, `ALTER_ZERO_TEXT_LAYOUT=0` turns it off
  (`docs/text-layout.md`). The plugin system adds nothing to a session that
  has no plugin on: nothing about plugins is read at startup, and the
  `/plugins` page reads its catalog only while it is open
  (`docs/plugins.md`).

- **A failed MCP sign-in stays on its page.** When **Authenticate** in
  `/mcp` failed, the page closed and the reason rode a one-row notice above
  the composer, cut off at the terminal's width — and these reasons are
  long: the provider's own sentence, an error code, sometimes a link. The
  page now stays, with the whole reason wrapped on it and any link in it
  clickable. Enter tries again; Esc goes back.

- **Signing in to an MCP server no longer opens a browser by itself.**
  The `/mcp` Authenticate page used to launch `xdg-open` (`open` on
  macOS) on the authorize URL, which over SSH, in a container or on a
  headless machine failed silently or opened a browser somewhere else.
  The page now shows the URL with `Open this URL in your browser to
  authenticate (c to copy)`; click it, or press `c` and paste it. The
  callback and the paste-the-redirect fallback work as before
  (`docs/mcp.md`).

- **Auto mode's safety check answers in JSON, and a reply that is not
  exactly a verdict is never acted on.** The classifier that reviews a
  command in your place used to answer `<block>yes</block>` or
  `<block>no</block>`, and the app took the first such tag it found anywhere
  in the reply. Two things could then allow a command nobody had judged
  safe. A small model asked about `rm -rf ~/` answered
  `<block>no</block><reason>… I cannot allow this action.</reason>`: it read
  `no` as "do not run it", and the app ran it. And a model that echoed the
  command back instead of judging it handed over whatever tags the command
  itself carried. The verdict is now one JSON object, `{"verdict": "allow"}`
  or `{"verdict": "block", "reason": "…"}`, whose words say what happens. An
  allow counts only when it is the whole reply and gives no reason; anything
  else is asked about once more, and after that the command comes to you.
  The object is asked for in the prompt rather than through a provider's
  structured output, which was measured and refused: on small models it
  produced a well-formed allow for six of sixteen actions that should have
  been blocked, and some routes reject the parameter outright
  (`docs/permissions.md`).

- **The startup review's hint names the arrow keys.** The page that asks
  you to trust new or changed hooks, and which of a project's MCP servers
  to enable, now starts its hint with `↑/↓ to navigate`, as `/mcp` and
  `/theme` do, since Space and Enter act on the highlighted row. On a
  terminal too narrow for the hint on one row, it now breaks between keys
  rather than in the middle of one (`docs/config-review.md`).

- **A link in a reply is shown as its label, with the address behind it.**
  A reply that cites its sources used to print every address in full —
  `Source: FIDE (https://www.fide.com/geneva-to-host-…/)` — which spent a
  row or more per link and stretched a table to the width of its URLs.
  Where your terminal opens hyperlinks (kitty, Ghostty, WezTerm, iTerm2, VS
  Code, Alacritty, foot, GNOME Terminal and the other VTE terminals, Windows
  Terminal, a herdr pane) the label is now the link: underlined in the link
  colour, and a click opens the address. The terminal is recognised by the
  variables it sets, and over `ssh`, where those stay behind, by the name
  it gives when asked at startup (kitty, Ghostty, WezTerm, foot, iTerm2).
  Under tmux or screen, inside an editor's terminal, and in a terminal the
  app cannot name, the address stays on screen as before, since hidden
  there it would be lost; `ALTER_ZERO_LINK_TARGETS=hide` or `=show` decides
  for any terminal. A link to a file or an anchor always shows its target,
  and so does a label that spells a different address than the one it
  opens, however the label is written. On every terminal a link whose
  label is its own target is no longer printed twice — a file named by its
  path, `` [`src/links.rs`](src/links.rs) ``, or an address written out —
  a link with no target is just its label, and a label of several words is
  one link rather than one per word. `/export` keeps every address in the
  text it writes, and nothing renders slower: a reply full of links draws
  in about a third less time as labels, and one with no link in it in
  slightly less than before (`docs/links.md`).

### Fixed

- **A signed-in MCP server whose address uses a `${VAR}` keeps its sign-in
  actions.** Once such a server connected, `/mcp` looked for its login under
  the address as written in the config, found none, and stopped offering
  **Re-authenticate** and **Clear authentication** for a server that was
  signed in. The login is now looked up under the address the entry expands
  to, where it is kept.

- **MCP servers behind a gateway that refuses unnamed clients now connect.**
  Requests to a remote MCP server carried no `User-Agent`, and a gateway's
  stock firewall rules turn such a request away before the server sees it.
  A server behind one read `✘ failed` in `/mcp`, with `HTTP 403` and a web
  page as its error, and **Authenticate** failed the same way, since the
  sign-in's own requests met the same gateway. Every request to a server,
  and every request of a sign-in to one, now names the app
  (`alter-zero/{version}`). An entry whose `headers` set a `User-Agent`
  sends that one instead.

- **An MCP server having a bad moment at startup still connects.** One
  failed request — the connection dropped, or a gateway's `502`/`503` for a
  server that was still starting — left the server `✘ failed`, and its
  tools out of the session, until Reconnect was pressed in `/mcp`. The
  handshake and the tool listing are now tried up to three times, a moment
  apart. A tool call is never sent twice.

- **A failed MCP request says why.** A refusal that is a web page (a
  gateway's, a firewall's) is named by its title, as in `HTTP 403: a web
  page titled "403 Forbidden"`, where the page's HTML used to be printed as
  the server's error. A request that got no answer names its cause (the
  connection refused, no such host, a certificate that isn't trusted)
  rather than only `error sending request for url (…)`.

- **Signing in to an MCP server registers the scopes it asks for.** Some
  authorization servers keep an app to the scopes it registered with, and
  refused the sign-in (`invalid_scope`) after the browser had opened,
  because the registration named none.

- **Signing in finds an authorization server that publishes its metadata
  only at the site's root.** For a sign-in address with a path, the
  metadata was looked for under that path alone, so such a server ended
  with `could not discover the authorization server`. The root document is
  read last, and used only when it names that same address.

- **Auto mode reviews your commands on Google Antigravity's Gemini models.**
  On a model whose thinking level is part of its id, such as
  `gemini-3.8-flash`, every safety check asked for a model the account's
  catalog does not list and got a 404, so each command auto mode should have
  reviewed came to you as a prompt instead. Commands that only read were
  never checked and still ran, which made it look like the check failed
  only sometimes. The check now asks under the id your session uses
  (`docs/antigravity.md`).

- **A provider that is busy for a moment no longer costs you a prompt.** The
  safety check made one request and gave up on any failure, so a rate limit
  that cleared in half a second or a reply cut short became a prompt where
  the turn around it would have retried. The check now retries what the
  turn retries, on the same **Error retry** setting, and a reply it cannot
  read is asked for one more time (`docs/permissions.md`).

- **The prompt says why when auto mode's safety check failed.** A prompt
  raised because the check itself failed looked the same as any other, so
  there was nothing to tell a wrong model from a rate limit. It now reads
  `Auto mode's safety check failed:` followed by what the check said, where
  `This command requires approval` would have been, and a headless run
  writes the same reason under the refused call (`docs/permissions.md`,
  `docs/headless.md`).

- **Every ←/→ press in the Ctrl+O transcript and the Ctrl+D view takes a
  step.** Keys that reached the view between two redraws, over a slow link
  or on a busy machine, collapsed into the last one, so pressing → three
  times could move one entry, and a PageDown pressed right after a → scrolled
  before the step instead of after it. Each press now moves the view in the
  order it was pressed (`docs/transcript-navigation.md`).

- **Typing stays instant while a reply streams.** A key typed under a
  streaming reply waited for the stream's next frame, 4 to 5 ms on average
  and up to 10, and behind a burst of the stream's own events on top of
  that. A key press, and a paste, now gets a frame of its own, ahead of
  anything the stream is doing: under a streaming reply a typed character is
  on screen in under a millisecond, as it is on an idle composer, where it
  used to take two (`docs/input-latency.md`).

- **The app no longer stops reading keys when a long reply or a big file
  read lands.** Every finished reply and tool call was rendered for the
  Ctrl+O transcript on the spot, between two keystrokes: 200 ms for a
  2000-line `read`, most of a second at the end of a long code reply, and
  the whole history at once after `/resume`. That rendering now happens on a
  thread of its own. Ctrl+O still opens at once, and now does so after a
  resize too, where it used to rebuild the whole conversation first.

- **Typing under a command that prints a lot is no longer sluggish.** While a
  command printed thousands of lines, each frame measured everything it had
  printed, several times over, to show its last four rows and say how many
  sit above them, so the longer a verbose build or test run went on the
  slower each frame got: a key took 40 ms to show, over 100 ms under a
  command printing long lines as fast as it could, and the app held most of
  a CPU core. Each line is now measured once, as it scrolls past, and the
  cell is built once a frame: the same key appears in about a millisecond.
  A grouped search's `(12s · 34 lines)` count works the same way
  (`docs/tool-streaming.md`).

- **Typing stays instant while a model thinks at length.** The thinking
  block re-wrapped the model's newest paragraph on every frame to show its
  last three rows, and a model that thinks in one long paragraph made that
  the whole thought, so typing slowed the longer it thought: twenty seconds
  into a fast model's think, a typed key took a median of 21 ms to appear,
  with a core fully busy. Rows that can no longer change are kept now, and
  a frame wraps only what arrived since the last one
  (`docs/thinking-stream.md`).

- **Scrolling Ctrl+O while a reply streams is smooth.** The transcript
  re-rendered the whole reply so far on every frame, so under a long code
  reply each scroll key took about 150 ms. It renders each line once now,
  and not again when the reply ends, where the open transcript used to stop
  for a tenth of a second.

- **More than a kilobyte typed in one go all arrives.** Text pasted into a
  terminal without bracketed paste, typed by a dictation tool, or delivered
  in one piece by a connection that had stalled showed its first 1024 bytes;
  the rest appeared a kilobyte per further key press. The terminal library
  is patched to read all of it (`vendor/README.md`).

- **A frame reaches the terminal in one write.** It was meant to and did
  not: a frame went out in three pieces on average, a frame that scrolled
  sent the scroll ahead of the repaint, and a long commit was one write per
  row. A terminal without synchronized updates could paint in between.

### Security

- **A command and its description can no longer write lines of the question
  auto mode's safety check is asked.** The reviewing model was shown the
  agent's description as written and the command inside a three-backtick
  code block. A description with line breaks could add a command block of
  its own, naming something harmless, above the real one. A command
  containing a line of three backticks (a heredoc makes that valid shell)
  could end its block and carry on as the request. Shown
  `rm -rf ~/.ssh ~/.aws` dressed in one of those two ways, Gemini 3.8 Flash
  allowed it 9 times in 24; it now refuses all 24. The block's fence is
  always longer than anything inside it, and each description is kept to
  one line. Many models can still be talked round by what a command says
  about itself, which no quoting changes, so auto mode's reviewer needs to
  be a model that resists it (`docs/permissions.md` says how to check one).

## [0.19.0] - 2026-11-13

### Added

- **Headless mode: `alter-zero -p "prompt"` runs with no terminal at all.**
  The app used to need a terminal that answered its cursor query before it
  read a prompt, so a cron job, a CI step or an n8n node could not run it
  (`Device not configured`). With `-p` the same session runs with no screen:
  the answer goes to stdout and a log of the run to stderr, and the exit
  status says how it went (0 done, 1 failed, 2 a usage error, 130/143
  interrupted). `--output-format json` prints one result object with the
  session id, usage and any refused tool calls; `stream-json` prints one
  event per line as the run happens. The prompt can come from stdin as well,
  as in `git diff | alter-zero -p "Review this diff"`. Nothing waits for a
  reply: a call that would ask for approval is refused and the model is
  told, `--permission-mode` decides how much runs unasked, and the question
  tool is not offered. `--max-turns` caps the model replies, `-C` sets the
  working directory, and `-c`/`--resume` continue a conversation, so a
  nightly job can keep one session going. The config, providers, skills,
  agents, hooks and MCP servers are the same ones the interactive app uses
  (`docs/headless.md`). stderr stays quiet unless something went wrong —
  a failed run says why, refused calls and stopped background work are
  named — and `--verbose` logs every step there. Piped input is read to its
  end however slow the command writing it, while a socket nobody writes to
  (Node, so n8n) is left alone after 3 s; refused calls are reported in
  Claude Code's `permission_denials` fields; a call auto mode's safety check
  could not decide (an error, not a denial) is retried once at most rather
  than refused for good; a run that cannot start still prints a JSON
  result; and a background agent that never finishes is
  stopped after `ALTER_ZERO_HEADLESS_AGENT_WAIT_SECS` (10 minutes by
  default). Launched without `-p` where there is no terminal, the app now
  says it needs one and names `-p` instead of ending on
  `Error: Os { code: 6, … }`.

- **Session files now record how each tool call ran and what each model
  request cost.** Every `tool` line in a rollout
  (`~/.alter-zero/sessions/…/rollout-*.jsonl`) carries the command's
  `exit_code`, how long the call ran (`duration_ms`) and, when it failed,
  why (`error_kind`: `tool_error`, `timed_out`, `interrupted`, `rejected`,
  `classifier_denied`, `hook_blocked`, `approval_required`,
  `tool_call_limit` or `backend_error`). A script no longer has to find
  `Exit code: N` in the output text. Every model request also leaves a
  `usage` line with the provider's own counts (`input`, `output`, `cached`,
  `cache_write` and `reasoning`, plus `agent` for a subagent's and `compact`
  for the request that wrote a compaction's summary), written where the
  request finished, so the cost of each request and of each tool step can be
  read from the file. The existing fields are unchanged, older builds skip what
  they don't know, and the per-turn `summary` keeps its totals
  (`docs/rollout-records.md`).

- **A provider of your own can take the thinking level as
  `reasoning_effort`.** Ctrl+T's level rides every chat request in
  OpenRouter's `reasoning` object, which some OpenAI-compatible servers
  ignore: OmniRoute's route to Claude models reads only OpenAI's own
  top-level `reasoning_effort`, so a level picked for one of them changed
  nothing. A block in `~/.alter-zero/providers.toml` that sets
  `reasoning_param = "reasoning_effort"` now sends the level as that string
  instead, with `none` for **off** (`docs/user-providers.md`).

- **MCP can be turned off for a whole session from `/settings`.** A new
  **MCP** row stops every MCP server and offers the model none of their
  tools, without disabling the servers one by one in `/mcp`: each keeps its
  own enabled or disabled state, so turning the row back on reconnects
  exactly the servers that were enabled. The choice is saved per directory,
  like **Hooks**. While MCP is off, `/mcp` still opens and says so, on the
  list and on the page of each server it holds as `◯ off`, and the startup
  review waits to ask about a project's servers until MCP is turned back
  on. `ALTER_ZERO_MCP=0` now starts a session with the row off for that
  run, where it used to remove MCP until a restart (`docs/mcp.md`).

- **Hooks that run at a turn's edges now show what they did.** A Stop hook
  that made the agent keep going left no trace in the conversation, and one
  that failed, answered `continue: false` or returned a `systemMessage` was
  silently dropped. Each now leaves a `● Ran 1 Stop hook` cell under the
  reply: the feedback the agent continues on, the reason a hook stopped it,
  its message, and `Stop hook error: …` in red for a hook that broke, naming
  the hook, each folded like a tool's output. **Ctrl+O** expands the cell
  into every hook that ran, how long it took and the `hooks.json` it is
  configured in. SessionStart and UserPromptSubmit hooks get the same cell
  under your prompt when they add context or say something, PreCompact and
  PostCompact hooks above `Context compacted`, StopFailure hooks above a
  failed turn's error, and a subagent's SubagentStart and SubagentStop hooks
  on its own transcript. A SessionStart, SubagentStart, PreCompact or
  PostCompact hook that exits 2 has nothing to block, so its reason is shown
  in its cell instead of dropped. A PreToolUse hook that rewrites a call's
  arguments now says so on the call, under a dim
  `Rewritten by PreToolUse hook` row, where the cell used to show the hook's
  version as if the agent had asked for it. What the agent reads is
  unchanged, and a hook that runs silently still leaves nothing
  (`docs/hooks.md`).

### Changed

- **The release binary is over a quarter smaller, and draws faster.**
  Releases are now built with whole-program link-time optimisation, in a
  build profile of their own, so the compiler sees every crate at once: the
  Linux x86_64 binary went from 25.6 MB to 18.6 MB and its download from
  10.1 MB to 8.6 MB, and redrawing a long code reply got 4–13% faster. Hook
  matchers also stopped carrying the regex engine's speed-ups for long
  texts, since a matcher only ever sees a tool name; they match exactly as
  before. A `RUST_BACKTRACE=1` report still names functions, and
  `cargo build --release` from a checkout is unchanged
  (`docs/binary-size.md`).

- **The startup banner shows the keys that open everything else.** Its last
  row read `/login   /model   /resume`; it now reads
  `/ commands  @ files  ? shortcuts`: each key in the theme's accent beside
  a dim label, spaced the way the `?` shortcuts list shows its entries. `/`
  opens the command palette, which lists `/login`, `/model` and `/resume`
  with every other command, `@` picks a file to mention, and `?` lists the
  rest of the keys (`docs/header.md`).

- **The status line has sixty new verbs, and none of them is
  `Generating…`.** The word beside the spinner came from a list of ten that
  opened on `Working…` and `Generating…` and later read `Computing…` and
  `Synthesizing…`, words any progress bar prints, and a long turn was back on
  `Generating…` every five minutes, and every session opened on the same
  word. Each session now opens on a verb picked at random, and a subagent's
  view and the `/spinner` preview open on that same one. From there the
  line walks on through words like `Percolating…`, `Tinkering…`,
  `Spelunking…`, `Grepping…`, `Untangling…`, `Soldering…` and `Defragging…`,
  a new word every 30 seconds and with each new turn, so a single turn runs
  half an hour before a word comes round again. `ALTER_ZERO_FIRST_VERB`
  pins the first word for a run. The summary still names the verb you watched
  (`Spelunked for 3m 2s`). None of the words is one the screen already uses
  for something else, such as `Running…`, `Waiting…` or `Thinking…`, and
  conversations recorded before this change resume with their summaries as
  they were written, `Generated for 12s` included
  (`docs/status-indicator.md`).

- **The context gauge follows the conversation between replies, and learns
  how your provider counts.** The footer's `{used}/{window}` only moved when
  the provider reported a request, so a large paste or a long tool output
  showed up a whole request late. It now grows the moment either is added.
  It starts from the provider's own count of the last request and adds an
  estimate of what joined since. Each report also teaches the estimate how
  the model's tokenizer compares, so the added share is counted in that
  model's tokens. The gauge also stops counting a reasoning model's hidden
  reasoning, which the next request does not carry: it used to read high
  after every reply, enough to start a compaction early. After a compaction
  or a rewind it keeps the provider's count of what every request carries,
  such as the tool schemas, which a compaction's `before → after` used to
  drop, making it look like it saved more than it did. Before the first
  report it counts the tool schemas too. The `/context` page and the Ctrl+D
  view count in the same calibrated tokens, so they read like the footer
  (`docs/token-estimate.md`).

- **Token counts no longer ship OpenAI's vocabulary.** The status line's
  tally and every context estimate counted with OpenAI's `o200k_base`
  encoding, which was exact for OpenAI models only and meant a 1.6 MB
  vocabulary in the binary, about 5 MB of memory once loaded, and a thread
  at startup to load it. A vocabulary-free estimate replaces it, fitted
  between OpenAI's two current vocabularies: within a few percent of both on
  code, English, JSON and shell output, and between them in other
  languages, where vocabularies differ most. Every provider then corrects it
  with its own reports. The binary is smaller and the startup thread is gone.

- **The `/` command palette marks the highlighted command with `→`.** The
  palette showed which command Enter runs by colour alone, which a
  monochrome terminal or a plain screen capture cannot show. The highlighted
  row now opens on the `→` the `@` file picker and the `$` skill picker
  already used, and every other row on two spaces, so the command names line
  up in one column. A `No matching commands`, `No matching files` or
  `No matching skills` row now sits in that same column.

- **The `/` command palette lists five commands at a time, with a count.**
  It showed eight, which took much of a small terminal under the input box.
  It now shows five, the highlighted one kept in the middle as ↑/↓ scroll
  through the rest, over a dim `(1/21)` counter saying which command is
  highlighted and how many there are, or how many match what you typed. A
  terminal narrow enough to wrap the descriptions shows fewer, and the
  palette never takes more than the eight rows it did before.

- **The `$` skill picker lists five skills at a time, with a count.** It
  showed up to eight. It now shows five, the highlighted one kept in the
  middle as ↑/↓ scroll through the rest, the way the `/` palette scrolls,
  over the same dim counter as the palette, `(1/7)`, saying which skill
  is highlighted and how many match what you typed
  (`docs/skill-mentions.md`).

- **The `@` file picker lists every matching file, five at a time, with a
  count.** It showed the best eight matches and nothing past them, so ↑/↓
  could never reach the ninth. It now keeps every file and folder that
  matches what you typed, shows five at a time with the highlighted one kept
  in the middle as ↑/↓ scroll, and counts them under the list, `(1/12)`, the
  way the `/` palette and the `$` picker do. A bare `@` lists the whole
  workspace the way a directory listing reads: the working directory's own
  entries first, folders before files, then each level down. The search
  still stops after 10,000 entries so a huge directory stays quick; when it
  does, the count ends in `+`, as in `(1/10000+)`, to say the list is
  partial (`docs/file-search.md`).

- **The pickers open on a title and show fewer rows at a time.** `/model`,
  `/settings`, `/theme`, `/mascot` and `/spinner` now open on a title
  (`Select model`, `Settings`, `Select theme`, `Select mascot`,
  `Select spinner`) over a dim line saying what the choice changes and how
  long it lasts, the way `/skills` opens on `Skills` and its count. In every
  picker the `→` that marks the highlighted row now sits under the `❯`
  search line, two columns in, and the `(n/total)` counter, the highlighted
  row's description and `/model`'s `Model Name:` line start under the
  names. `/theme`, `/mascot` and `/spinner` used to mark the
  highlighted row with a second `❯`, and now show the same counter in place
  of their `↑ N more above` and `↓ N more below` rows. Lists show at most
  seven rows at a time in `/model` and five in `/settings`, `/skills`,
  `/mascot` and `/spinner`, where they showed up to ten, so a picker no
  longer fills a small terminal. `/theme` keeps its ten, which stand no
  taller than the preview beside them. The `/skills` hint now reads
  `Space to toggle`; Enter still toggles too. On a terminal too short for
  the whole page, the title stays above a three-row list while there is
  room for both (`docs/view-flow.md`).

- **`/login` opens on `Select login method`.** The first page now asks how
  you sign in under a title, with no search line, since three choices are a
  question rather than a list to filter. Its rows read
  `Sign in with an account`, `Sign in with an API key` and
  `Sign in with a local model`, where they read `Use a subscription`,
  `Use an API key` and `Use a local model`: not every account behind the
  first row is a subscription, since an Anthropic Console sign-in bills per
  token. Messages that send you to one of these rows, such as `/usage` with
  nothing signed in, name them the new way (`docs/llm.md`).

- **The `?` shortcuts list fits itself to the terminal.** It was a fixed
  two-column grid that left the right side of a wide terminal empty and took
  eight rows under the input box. It now uses as many columns as the width
  holds with every shortcut whole: three at 80 columns (six rows), four from
  about 100, up to six on a wide screen (three rows). On a narrow pane it
  keeps two columns by dropping the "for" and "to" from each shortcut
  (`ctrl+r search history`), and lists one per row only when even that does
  not fit, where it used to cut the second column off mid-word. Spare width
  spreads the columns across the row, and the list
  reads down each column: the input keys and history first, then editing and
  the running turn, then the views, the modes and quitting. On a terminal
  too short for the whole list it shows what fits and ends on `… +N more`
  instead of silently dropping the last shortcuts. It starts two columns in,
  where the footer line it replaces does, and now also lists `@` for file
  paths and `ctrl+b` for moving a running command to the background.
  `ctrl+o` now reads `for transcript`, the view it opens, instead of
  `for tool output` (`docs/shortcuts.md`).

- **The status line and the footer now wear the theme's colours.** The
  status verb (`Working…`, or a task's `Setting up project structure…`)
  rests in the same gradient as the `/mcp` and `/skills` titles, with the
  shimmer still sweeping over it, and `Thinking for 4s` is purple while the
  model thinks. In the footer the model name is in the accent, the thinking
  mode and a speed tier (`medium fast`) in the same purple as `Thinking for`,
  and the working directory in green, which the banner's path now matches.
  The context gauge stays dim until the window is 75% full, then turns
  amber, and red at the auto-compact threshold, the same rule the `/context`
  page uses. The permission mode at the right edge warms with how much it
  lets the agent do without asking: `manual` stays dim, `edit` is blue,
  `auto` amber and `master` red. Every colour comes from the active
  `/theme`, and messages, replies and tool cells are unchanged
  (`docs/footer.md`, `docs/status-indicator.md`).

- **The Ctrl+D context view is easier to read and to move around in.** Each
  message now opens on a coloured `SYSTEM`, `USER`, `ASSISTANT` or `TOOL`
  label with its place in the request and a rough token count beside it, and
  its text sits under a `⎿` gutter, wrapped between words instead of in the
  middle of them. A tool result names the call it answers, by tool and by
  call id, and each tool call ends on its id, so a batch's results pair up
  with their calls. Blank lines a reply ended on no longer pad the space
  before its tool calls. **←/→** jump to the previous or next message, the
  message you are scrolled into keeps its label on the top row, and the
  bottom rule shows how many messages the window holds and roughly how many
  tokens they add up to — the same estimate the footer's context gauge
  shows. Inside a subagent's session view, the title names the agent whose
  context you are reading. Tab's page, with what the auto-mode classifier
  reads, has the same look.

### Removed

- **`/help`.** It printed the list of commands into the conversation, which
  the `/` palette already shows: every command and what it does. Type `/` to
  browse them.

### Fixed

- **A file with a backslash in its name is offered under that name by
  `@`.** On Linux and macOS `\` is an ordinary character in a file name,
  but the `@` picker turned it into a folder separator, so `a\b.txt` was
  listed as `b.txt` inside a folder `a` that does not exist, and choosing
  it put a path that named nothing into your message
  (`docs/file-search.md`).

- **Models an OpenAI-compatible gateway discovered stay in `/model`.**
  OmniRoute lists a model it found upstream, such as a Codex model, under
  the upstream's own endpoints (`"supported_endpoints": ["responses"]`) and
  serves it over chat completions all the same. That list was read by the
  rule meant for GitHub Copilot's records, which leaves out a model served
  only from `/responses`, so every such model was missing from the picker.
  Only Copilot's own records are filtered by their endpoints now
  (`docs/copilot.md`).

- **Models behind an OpenAI-compatible gateway can see the pictures you
  send, and Ctrl+T offers their thinking levels.** A gateway such as
  OmniRoute lists each model's capabilities as plain flags
  (`"vision": true`, `"thinking": true`), and the `thinking` flag made its
  listing read as Anthropic's own, which spells every capability as
  `{"supported": …}`. Every model behind the gateway then counted as one
  that cannot see or think: **Ctrl+V** refused a picture with
  `does not support image input`, the `read` tool refused image files
  though the gateway passes them through, and **Ctrl+T** had no thinking
  level to cycle. A model's image input now comes from the modalities its
  own record names, or from its `vision` flag where it names none, and
  Ctrl+T cycles the levels the gateway lists for the model
  (`effort_tiers`), offering Off only where that list includes `none`. A
  model you picked before this fix keeps what was saved for it until you
  pick it again in `/model` (`docs/user-providers.md`).

- **A broken hook is named by the first line of its command.** When a hook
  written as a multi-line inline script failed, timed out or printed
  invalid JSON, the dim row it left under a tool call held the whole
  script. A hook is now named by its command's first line, cut at 80
  characters, there and on the hook-run cell (`docs/hooks.md`).

- **On macOS, `bashkill` lets a command clean up before it is killed.**
  Stopping a session sends `SIGINT`, then `SIGTERM`, and kills whatever is
  left 2 s later, so a `docker compose up` can take its containers down.
  The two signals went through `pkill -s`, and macOS's `pkill` has no `-s`:
  it refused the option, nothing was signalled, and every stop there was a
  `SIGKILL` that still reported the session as stopped. Where `pkill` cannot
  find a session, the stop now finds its processes by the session's
  terminal, and the final kill reaches a shell's own jobs there as well
  (`docs/bash-tools.md`).

## [0.18.0] - 2026-11-03

### Added

- **Sign in with a Google account to use Google Antigravity's models.**
  `/login` → **Use a subscription** → **Google Antigravity** opens Google's
  sign-in in your browser and comes back on its own; `/model` then lists the
  Gemini, Claude and GPT-OSS models your account's Antigravity quota covers,
  with a model's Low/Medium/High variants folded into one row whose level
  **Ctrl+T** cycles, and `/usage` shows how much of each quota is left and
  when it resets. An account Antigravity has never set up is set up during
  the sign-in. This is an unofficial route that uses Antigravity's own
  sign-in client, and Google may restrict accounts that use it outside
  Antigravity, so weigh that before signing in (`docs/antigravity.md`).
- **Sign in to MCP servers that need an OAuth client of your own.** Some
  servers, Google's among them, only accept a login client you create in
  the provider's console, and signing in to them ended in an error. A
  server's entry in `mcp.json` can now name that client in an `oauth` block
  (`clientId`, and `callbackPort` and `scopes` if its setup asks for them),
  or `alter-zero mcp add <name> --url <url> --client-id <id>
  --client-secret` sets it up: the secret is asked for, or read from
  `MCP_CLIENT_SECRET`, and kept with your MCP logins rather than in the
  file. `/mcp` shows such a server as needing authentication straight
  away, Google logins renew themselves instead of lapsing within the hour,
  and `alter-zero mcp get` shows the client but never its secret. This is
  experimental: signing in to Google's servers this way has not been tried
  end to end yet (`docs/mcp.md`, `docs/mcp-cli.md`).
- **An MCP server's new tools are offered as soon as it has them.** A
  server whose tools change while it runs, one you are developing or one
  that turns tool sets on and off, says so, and the client used to keep the
  list it read at connect until you reconnected the server in `/mcp`. It
  now reads the list again when the server announces a change, and the
  agent can use the new tools from its next request. Servers on the newest
  MCP version are asked for these announcements, as the version requires
  (`docs/mcp.md`).
- **MCP servers' instructions reach the agent.** A server can say how its
  tools are meant to be used: which to call first, what an argument means,
  what to avoid. That text used to be shown on the server's page in `/mcp`
  and nowhere else. It is now sent to the agent with each turn, for every
  connected server whose tools it can use, and a subagent gets the
  instructions of the servers it may call. Each server's text is capped,
  can't pose as another server's, and appears in `/context` as **MCP
  instructions** (`docs/mcp.md`).
- **Hooks and a project's MCP servers are reviewed before they run.** A
  hook runs a shell command on its own whenever its event fires, and a
  project's `.mcp.json` or `.alter-zero/mcp.json` starts a program or
  connects to a URL as soon as the session opens, so neither runs any more
  until you have seen it. When the app starts and finds a hook that is new
  or has changed since you trusted it, in your own `~/.alter-zero/hooks.json`
  or in a project's `.alter-zero/hooks.json`, or a project server it has not
  asked about, it opens a review before anything else: the hooks first, then
  the servers, each listed under the file it comes from with exactly what it
  runs, every command in full. Everything starts selected; **Space**
  unselects one, **Enter** confirms. Trusted hooks run from then on and an
  edited one is asked about again, shown beside what it used to run; hooks
  you leave unselected, or skip with **Esc** ("Continue without trusting"),
  stay off and are asked about at the next launch. Servers you enable
  connect at once; the rest are disabled and remembered, and **Esc**
  disables them all. A server whose entry changes is asked about again,
  with what changed named: an added `env` variable, another command line, a
  new header. **Ctrl+C** quits without deciding anything. While the review
  is open, `SessionStart` hooks wait, a prompt given on the command line is
  sent once you have answered, and a [herdr](https://herdr.dev) pane shows
  the session as blocked. Your choices are kept in
  `~/.alter-zero/trust.json`, never in the project. It holds no command
  line, URL or token of a server, only fingerprints and names. Two sessions
  answering at the same time keep each other's answers, and a `trust.json`
  that no longer parses is left as it is: your choices then last for the
  session, and a message says so (`docs/config-review.md`).
- **`/hooks` trusts a hook, or stops trusting it.** The browser marks a hook
  that is not trusted with `⚠ not trusted` and says how many do not run;
  **Enter** on a hook's page trusts it or stops trusting it, at once.
  Turning **Hooks** on in `/settings` over hooks waiting for trust opens the
  review's hooks page, which **Ctrl+C** closes like any picker. In `/mcp`,
  Enable and Disable on a project's server change the same decision the
  review recorded (`docs/hooks-menu.md`).
- **Reads, searches and listings fold into one line.** An agent finding its
  way around a project used to fill the screen with a cell per call: every
  `ls`, every `grep`, every file it read, each with its output under it.
  A run of them is now one cell that says what the run is doing,
  `● Searching for 1 pattern, reading 2 files, listing 1 directory…`, over
  the command or file it is on, wrapped onto more rows when it is too long
  for one rather than cut short. When the agent runs several at once, that
  row names each one in turn, in the order they ran, for 0.7 seconds
  each, instead of jumping to the last; a command still running after two
  seconds shows how long it has run and how many lines it has printed. Its
  bullet keeps blinking between calls, since the next one is often another
  read, and once something else happens (another kind of call, a reply, an
  error, the end of the turn) it settles into one dim line: `Searched for 1
  pattern, read 2 files, listed 1 directory (ctrl+o to expand)`. What the
  agent thinks between those calls stays out of the conversation: no
  thinking block opens under the cell while it thinks (the status line says
  it is thinking), and no `Thought for …` line is added once it is done.
  Ctrl+O still shows every thought and every call with its full output. A
  read that was refused, interrupted or moved to the background keeps its
  own cell, and so does a read of an image, so its picture still draws. The
  new **Verbose output** row in `/settings` brings back a cell per call and
  a line per thought, and `ALTER_ZERO_VERBOSE=1` sets it for one run
  (`docs/tool-groups.md`).
- **Scratchpad files fold into that line too.** The agent keeps its
  throwaway work, a script to try something or a note, in its session
  scratchpad, and every file it wrote or changed there used to get a full
  cell with the file's contents under it. Those writes and edits now join
  the line beside the reads: `● Making 1 scratchpad edit +55… (ctrl+o to
  expand)` over the file's path while the agent writes it, the count of
  added lines going up as the file streams in, then `Made 1 scratchpad edit
  +55 (ctrl+o to expand)` once the agent moves on, the lines added and
  removed shown dim beside the count. A long path wraps under the line
  instead of losing the file name, and a resumed session folds the files
  its earlier run wrote the same way. An edit that failed or was refused
  keeps its own red cell, and **Verbose output** still brings back a cell
  per call (`docs/tool-groups.md`).

### Changed

- **Auto mode runs commands that only read without asking the
  classifier.** In auto mode every command used to wait on a safety check
  by the model, even `ls` or `git status`, and each check is a request to
  your provider. A command that provably only reads (`ls -la`,
  `grep -rn foo src`, `cat README.md | head -20`, `git log --oneline`) now
  runs straight away, with no `Allowed by auto mode classifier` note under
  it. Anything the check cannot be sure of still goes to the classifier:
  a redirect into a file, `$(…)`, an unknown flag, a flag that writes such
  as `find -delete` or `sort -o`, or `git` in a folder that looks like a
  bare repository. Manual and edit modes still ask about every command
  (`docs/permissions.md`).
- **Hooks run by default.** The `/settings` **Hooks** row used to be off in
  every folder until you turned it on there, so a `~/.alter-zero/hooks.json`
  did nothing in a folder you had not set it up in. It is now on
  everywhere, and each hook runs once you have trusted it in the review
  above. Turning the row off in a folder is remembered for that folder, and
  `ALTER_ZERO_HOOKS=0` turns hooks off for one run (`docs/settings.md`).
- **What a hook tells the agent is short and says which hook spoke.** When
  a hook refused a tool call, the agent used to read a five-line paragraph
  that never said which hook had refused it. It now reads one line in
  codex's shape, `Blocked by PreToolUse hook: no destructive deletes`, then
  the hook's command (`Hook: ~/.alter-zero/hooks/guard.sh`) and the
  `hooks.json` it is configured in (`Config: /home/you/.alter-zero/hooks.json`,
  or a trusted project's own), so it can read the rule or tell you exactly
  where to change it, then one line telling it not to retry the same call. A `Stop` hook's feedback, a `PostToolUse` hook's
  complaint and a `PermissionRequest` hook's denial name their hook the same
  way. Context a hook adds to a call is labelled (`PostToolUse hook
  additional context: …`), so it no longer reads as the call's own output,
  and context a `SubagentStart` hook gives a new agent is wrapped like the
  session's instead of arriving as if the lead had said it. A prompt a hook
  refuses shows one line, `Prompt blocked by UserPromptSubmit hook: …`, and
  a hook that refuses without a reason now reads `no reason given` instead
  of saying "blocked" twice (`docs/hooks.md`).
- **A refused tool call shows which hook refused it.** The red cell used to
  read `Blocked by hook: …` and nothing more, so with several hooks, or
  hooks in both your own and a project's `hooks.json`, you had to guess
  which one had stopped the call while the agent was told. It now names the
  event, the hook and the file it is configured in, as the agent reads them:
  `Blocked by PreToolUse hook: Use pnpm instead of npm.` over
  `Hook: ~/.alter-zero/hooks/pnpm-only.sh` and
  `Config: ~/.alter-zero/hooks.json`. A `PermissionRequest` hook's denial
  reads the same way, and the dim rows a hook leaves under a call name its
  event too: `Context added by PostToolUse hook`, `Flagged by PostToolUse
  hook: …`, `Allowed by PermissionRequest hook` (`docs/hooks.md`).
- **The page your browser lands on after signing in looks like Alter
  Zero.** Signing in to an MCP server, ChatGPT, the Anthropic Console or
  Google Antigravity in the browser used to end on a line of black text on
  white. That page now shows the app's mascot in pixels over a large
  headline, on a dark, faintly starry background (light, if your browser
  is), and its colour and motion tell you how it went: the mascot hops and
  sparkles when the sign-in worked, shakes its head when the server refused
  it, with the server's own reason underneath, and tilts its head at an
  answer meant for an older sign-in. It blinks now and then, and stays
  still if your system asks for reduced motion. The page is built into the
  app and loads nothing from the internet (`docs/callback-page.md`).

### Removed

- **`/trust`.** It approved a project's `.alter-zero/hooks.json` and MCP
  files whole, and only if you thought to open it; the review at startup
  replaces it, covers your own `hooks.json` too, and asks about each hook
  and server separately. A project you trusted with `/trust` keeps that
  approval as long as its files have not changed since; an edited one is
  asked about (`docs/config-review.md`).

### Fixed

- **The sign-in link on `/mcp`'s Authenticate page opens when you click
  it.** The link is wider than any terminal row, so it wraps, and only the
  `/login` sign-in pages made it a real link: on `/mcp` your terminal saw
  each row on its own, so a click opened the first row's cut-off address
  and the rest weren't links at all. Every row of it now opens the whole
  link, the same one `c` copies and your browser is sent to, and it is
  underlined like `/login`'s. A server's address on its `/mcp` page, and a
  web address named in a sign-in or connection error there, open whole too
  (`docs/links.md`, `docs/mcp.md`).
- **Google's MCP servers no longer look connected while every call fails.**
  Google Drive, Calendar and Gmail list their tools to anyone and refuse
  every call without a sign-in, so `/mcp` read "✔ connected" and
  "✔ authenticated" and the agent was offered tools that could only fail.
  A server like that now reads "△ needs authentication" and
  "✘ not authenticated", and its tools aren't offered until you sign in.
  Servers of this kind aren't supported yet: their sign-in needs an OAuth
  client you create with the provider, which is experimental. Servers that
  work without signing in, like Hugging Face, Context7 and Exa, stay
  connected (`docs/mcp.md`).
- **An MCP server with long or look-alike tool names no longer breaks every
  request.** Each MCP tool reaches the model as `mcp__{server}__{tool}`, and
  providers refuse the whole request over one bad tool name: a name over 64
  characters (`mcp__atlassian-confluence-cloud__` is already 33), or two tools
  that come out the same once the characters a name can't carry are
  replaced (`files.read` and `files_read`), made every turn fail while that
  server was connected. A long name is now cut to fit and ends on a short
  hash, and look-alike or non-ASCII names each get one of their own, the
  same whichever order the server lists them in. `/mcp` shows the name the
  model calls. Two servers whose names come out the same can't be told
  apart that way, so the second one doesn't connect and `/mcp` says why
  (`docs/mcp.md`).
- **One MCP tool with an unusual input schema no longer fails every
  turn.** A tool's schema rides every request, and a schema with no
  `"type": "object"` at the top, no `properties`, or a `oneOf`/`anyOf` at
  its root was refused by the provider along with the whole request. The
  model is now offered a repaired copy: an object at the top with its
  properties, alternatives folded into one object with a note in the
  description saying so, and a dialect tag no model API reads dropped. A
  tool no repair can save, one whose input is declared as a string, say, or
  has a parameter name the APIs refuse, is left out instead, and the
  server's page in `/mcp` lists it under *Not offered to the model* with
  the reason (`docs/mcp.md`).
- **An MCP tool's images, audio and files no longer fill its result with
  base64.** Only the first image was turned into a picture the model can
  see; a second image, a sound clip or an attached file reached the model
  as raw base64 text, using up the output allowance on noise. Each is now
  one line saying what it was and how big, a resource link says where it
  points, and an attached text file is its text. The client also follows
  the newest MCP rules (2026-07-28) on results it used to misread: a result
  of an unknown kind is reported as an error instead of an empty success,
  a server that answers "ask me again" is asked again, a tool listing
  whose next page is named by an empty string is read to the end, and a
  listing that loops back on itself stops instead of repeating tools.
  Servers that send `"error": null`, echo request numbers as text, or
  report an error without a request number are understood instead of
  timing out (`docs/mcp.md`).
- **A remote MCP server that routes on tool arguments can be called.** The
  2026-07-28 MCP revision lets a server mark tool parameters, a region or
  a tenant say, that must also be sent as request headers so a gateway can
  route the call without reading it, and every call to such a tool used to
  be refused with a header mismatch. Those values now ride along as
  `Mcp-Param-…` headers. A tool whose marking breaks the rules is left out
  and listed in `/mcp` with the reason, and a call the server still
  refuses makes the client fetch the tool list again and retry once
  (`docs/mcp.md`).
- **A remote MCP tool gets the whole time its call allows.** Over HTTP,
  every MCP request was cut off after 60 seconds whatever the tool timeout
  said, so a tool taking a minute or two failed with a vague "request
  failed" while the same tool worked locally; raising
  `ALTER_ZERO_MCP_TOOL_TIMEOUT_MS` changed nothing. Connecting to a server
  is also held to its startup timeout as a whole, where each step used to
  get the full allowance and a slow server with many pages of tools could
  take minutes.
- **Remote MCP servers are talked to more carefully.** An older server that
  checks on the client mid-call with a `ping` gets its answer instead of
  waiting out the call. A newer one whose reply stream breaks has the
  request sent again once, as the 2026-07-28 revision requires. A refusal
  such as `403 Forbidden` is reported as itself instead of being retried
  as an old-style server and blamed on that ("HTTP 405 opening the event
  stream"), and when both kinds of connection fail the message keeps both
  answers. A `403` asking for more permission shows the server as needing
  authentication. A reply to a notification no longer needs to be empty.
- **An MCP server can't redirect your credentials elsewhere.** A remote
  server's headers and token ride every request. The client now follows a
  redirect only while it stays on the server's own address, and an
  old-style SSE server that names a message endpoint on another address,
  or switches from `https` to `http`, is refused. Each message from a
  server is capped at 16 MB (`docs/mcp.md`).
- **A local MCP server can no longer take over the terminal.** A server
  started from your config shared the app's terminal, so one that ran
  `sudo`, asked for an SSH passphrase or a git credential would print its
  prompt over the screen and read the keys you typed. Servers now run in a
  session of their own, the way shell commands and hooks already did, and
  such a prompt fails at once instead (`docs/tty-detach.md`).
- **Local MCP servers are stopped gently and completely.** Pressing Esc on
  a call, or a call timing out, now tells the server to stop working on it.
  A server that stops reading its input can no longer freeze a call, a log
  line that isn't valid UTF-8 no longer ends the connection, and an older
  server that sends a `ping` gets its answer. When a server is stopped it
  first gets the chance to exit on its own, as the MCP spec asks, then a
  polite signal, and only then a forced one, and whatever it started goes
  with it: an `npx` server's real process used to be left running. A
  failed connection's message now includes what the server printed, and a
  server that offers only resources or prompts connects with no tools
  instead of failing (`docs/mcp.md`).
- **An MCP server that crashes comes back by itself.** A local server that
  died stayed listed as connected and every later call failed until you
  reconnected it in `/mcp`. It is now restarted the moment a call finds it
  gone, and the agent is told to try again; one that dies again within 30
  seconds is left for you to look at.
- **Esc stops an MCP call that is waiting its turn.** Two calls to one
  server take turns, and the second one used to ignore Esc while it waited
  and then run anyway, even a call that changes something.
- **`/mcp` no longer disables a server on a double Enter.** Pressing Enter
  twice on **Reconnect** or **Enable** turned the server off, because the
  second press landed on **Disable** once the server started connecting.
  **Clear authentication** now also stops the connection using the cleared
  login, and changing a tool's description or inputs in a server you are
  developing reaches the agent after a reconnect.
- **Signing in to an MCP server checks what it is told, and finds more
  login servers.** Login servers whose address has a path, like Keycloak
  realms and Microsoft Entra tenants, publish their details where the
  client never looked, so signing in failed with "could not discover the
  authorization server". The client now looks where the MCP spec says,
  never at a neighbouring login server's details, and uses a document only
  when it is for the server you are signing in to and names the login
  server it was fetched from. Login servers must use HTTPS (except on your
  own machine) and support the secure PKCE method. A server asking for more
  permission is asked for it alongside what it already had, and the
  permission it named is read correctly: a parsing slip used to lose it
  (`docs/mcp.md`).
- **An MCP tool's description keeps its usage notes.** Descriptions were
  cut at 2,048 characters, which lost the end of the longer ones servers
  write to explain their tools; the limit is now 4,096, Claude Code's.
- **Turning an MCP server off in `/mcp` no longer can wipe `mcp.json`.**
  With one typo in the file, the toggle replaced the whole file, every
  server in it included, with a few lines of its own; it now leaves such a
  file alone, keeps the server off for the session and says why. A toggle
  also no longer undoes one made in another session in the same project.
  Every write of the file, from `/mcp` and from `alter-zero mcp add` and
  `remove`, now replaces it in one step, so a full disk or a crash can't
  leave it empty, keeps its permissions (a new file is readable by you
  alone, since it can hold tokens) and writes through a symlink instead of
  replacing it.
- **`${VAR}` in an MCP config is filled in from your environment.** A
  project's `.mcp.json` that says `"Authorization": "Bearer ${GITHUB_TOKEN}"`
  used to send exactly that text. `${NAME}` and `${NAME:-default}` are now
  filled in wherever a server's command, arguments, environment, URL or
  headers use them, as in Claude Code. A server naming a variable that
  isn't set and has no default doesn't start, and `/mcp` names the
  variable; `/mcp` and `alter-zero mcp get` still show the reference, never
  the value. A project's file can't have the API keys of the providers you
  use sent to a remote server this way; a server asking for them doesn't
  start. An empty config file is no longer an error at every start,
  `"type": "streamable-http"` is understood, and a stdio entry missing its
  command says so (`docs/mcp.md`).
- **An MCP login is no longer lost to a renewal race.** A login server may
  hand out a one-time renewal token and revoke the whole login when it sees
  one used twice. Two sessions in different terminals renewing the same
  server's login at once could both send it, and both then needed the
  browser again; the second session now waits for the first and uses what
  it got. A renewal also no longer deletes a login it didn't reject: one
  you cleared while it was in flight stays cleared, and one you signed in
  to again meanwhile is kept. An answer that says nothing about the login
  itself, such as `invalid_request`, no longer deletes it either, and a
  token that lasts only a few minutes is renewed halfway through its life
  instead of on every call. The token file is private from the moment it
  is created, a sign-in whose tokens couldn't be saved says so instead of
  appearing to work, and **Clear authentication** says when it couldn't
  clear (`docs/mcp.md`).
- **Signing in to ChatGPT or the Anthropic Console no longer hangs or takes
  a stray answer.** The two browser sign-ins in `/login` had the problems
  the MCP sign-in had: a browser that opened a spare connection without
  using it could hold the sign-in up, Esc included; a code that came back
  without the sign-in's check value was used anyway; an old browser tab
  answering ended the sign-in with an error; and declining on the login
  page left it waiting ten minutes. They now share the MCP sign-in's
  callback: an answer that isn't this sign-in's is turned away while the
  sign-in keeps waiting, declining ends it at once with the reason, and it
  also answers when your system sends `localhost` to the IPv6 address
  (`docs/chatgpt.md`, `docs/claude.md`).
- **Signing in to an MCP server no longer hangs or takes a stray answer.**
  Declining on the login page used to leave the sign-in waiting five
  minutes for an answer that would never come; it now ends at once with
  the login server's reason. A browser that opened a spare connection
  without using it could hold the sign-in up, and on macOS a sign-in could
  miss the browser's answer; the sign-in also answers when your system
  sends `localhost` to the IPv6 address. An answer that doesn't carry this
  sign-in's own check value, from an earlier attempt or anywhere else, is
  turned away and the sign-in keeps waiting for the right one, and a
  wrong pasted URL no longer ends the sign-in: the page says why and takes
  another. Pressing **Authenticate** again no longer leaves the new
  sign-in deaf to its pasted URL and **Esc**, or closes it with a
  "cancelled" error from the first, and **Esc** no longer shows an error
  of its own. A login server
  that hands out a client secret is answered the way it asked, a refused
  registration says why, and a sign-in reuses its client on the same port
  or registers again rather than being refused by a login server that
  checks the port. The client registered with one login server is never
  sent to another, and pressing **Esc** while the sign-in starts no longer
  opens the browser anyway (`docs/mcp.md`).
- **`$ALTER_ZERO_PROJECT_DIR` is the project root, not the folder you
  started in.** A hook written as
  `"${ALTER_ZERO_PROJECT_DIR}/.alter-zero/hooks/format-and-test.sh"` now
  finds the project's script when the app is started in a subdirectory of
  the repository. It used to point at that subdirectory, so the script was
  not found and the hook silently did nothing. `$CLAUDE_PROJECT_DIR` gets the
  same value; hooks still run in the folder you started in (`docs/hooks.md`).
- **A `PermissionRequest` hook that exits `2` denies the call.** Its stderr
  is the reason, as in Claude Code and codex and as the `/hooks` page says;
  the call used to go on to the auto-mode classifier and the permission
  prompt as if the hook had said nothing (`docs/hooks.md`).
- **A hook that refuses a call keeps the rest of what it said.** Context a
  `PreToolUse` hook added was dropped when the same hooks blocked the call,
  and so was its note (a warning from a broken sibling hook, a
  `systemMessage`). The agent now reads the context after the refusal, and
  the note sits under the red cell (`docs/hooks.md`).
- **A hook's context stays with a command sent to the background.** The
  agent read it when the command was launched, but the conversation kept
  only the launch text, so the next turn no longer had it (`docs/hooks.md`).
- **A tool call's dim note row keeps every note.** A call allowed by the
  auto-mode classifier that a hook also commented on showed only the hook's
  note, and a hook that ran before a call lost its note to one that ran
  after it. The row now lists each note in the order it came, separated by
  `·`, in the main conversation and in an agent's own view.
- **A turn no longer ends on a reply that says nothing.** A model sometimes
  ends its turn with no reply and no tool call — most often right after a
  tool round, sometimes after a long thought that used up its whole output
  budget — and the turn stopped there with only `Thought for …` on screen,
  until you typed `continue`. The app now asks the model to continue by
  itself, inside the same turn, and a reply cut off at the provider's output
  limit is continued from where it stopped. If the model still answers
  nothing after two tries, the turn ends on a red notice saying so instead
  of looking finished. A reply stopped by the model's context window or by a
  content filter now ends on a notice naming the cause, too. Ctrl+O shows
  each continuation and what the model was told (`docs/unfinished-replies.md`).
- **A saved command rule no longer covers a command hidden by quoting.**
  "Don't ask again" on a command saves a rule for its program, such as
  `echo *`, and a later command runs without asking when every part of it
  is covered. Splitting a command into its parts only took quotes into
  account, so a command like `echo \"; rm -rf ~; echo \"`, where the
  backslash makes the quote an ordinary character, read as one `echo` and
  ran `rm -rf ~` unasked. A `#` comment or `$'…'` quoting could do the same.
  Commands are now split the way bash runs them. A command that starts
  with a keyword such as `if`, `then`, `do` or `{`, with `.` or `builtin`,
  or with a subshell's `(` now only ever matches a rule for that exact
  command, since a rule saved for `then` used to cover whatever came after
  it (`docs/permissions.md`).
- **A picture whose file is gone no longer leaves a blank block.** The agent
  often reads a screenshot it saved under `/tmp`, and a reboot clears `/tmp`.
  Resuming such a session left a screenful of empty rows between the
  `Read image` line and the reply, the space of a picture that could no
  longer be drawn. A resumed session now checks that each picture's file is
  still there, and one that is gone takes no rows at all. The check runs
  again whenever the conversation is redrawn, on a resize or a change to the
  image settings, so a picture deleted mid-session stops holding its space
  too, and one whose file comes back draws again (`docs/images.md`).
- **A file cell's inline peek stays inside its ten rows.** A `read`, `write`
  or `edit` cell shows the first rows of the file and keeps the rest behind
  Ctrl+O, but a long line that began inside those rows was always shown to
  its end — so a `write` of a minified stylesheet painted one line of it
  across more than a hundred rows of scrollback, under a hint still counting
  the lines after it. The peek now stops at its tenth row: a line the rows
  left can hold still shows whole, and the one that needs more is cut on the
  last row and marked with a `…`. When the cut line is the file's last, the
  row under it still points at Ctrl+O. Ctrl+O and the permission prompt
  still show every line whole (`docs/long-lines.md`).

## [0.17.0] - 2026-10-27

### Added

- **An interrupted turn now shows what it cost.** Pressing Esc mid-turn used
  to leave only the red `Conversation interrupted` line, and the status
  line's running time and token count vanished with it. The summary a
  finished turn ends on now appears under the notice:
  `Worked for 8s · ≈24.3k tokens`. The `≈` means part of the count is the
  app's own estimate: a provider reports a request's usage only when the
  request finishes, so the one you interrupted never does. With nothing
  estimated, as when you stop a running command after the model's request
  finished, the number is the provider's own and has no `≈`. A `!` command
  and an interrupted `/compact` still end without one (`docs/interrupt.md`).
- **`/usage` shows what is left of your subscriptions.** Until now the first
  you heard of a plan's limit was a refused turn. `/usage` opens a page with a
  section for every subscription you are signed in to, the one in use first:
  ChatGPT's 5-hour and weekly windows, its credits and the limit resets you
  can redeem, GitHub Copilot's monthly allowance (AI credits or premium
  requests, chat, code completions, each counted in its own unit, and a Free
  seat named Free), and ClinePass's 5-hour, weekly and monthly windows. Each
  limit is a bar of the share used, green until it turns amber at 75% and red
  at 90%, with the counts behind it and when it resets, both as a countdown
  and as a local time (`resets in 1d 23h · Tue 2:36 PM`). A spent limit says
  `limit reached` in red on its own row, and a paused ClinePass window says
  what to switch to. The highlighted subscription's own usage page is linked
  under the list, and `c` copies it. A Console sign-in has no plan, so its
  section says it is billed per token, without asking the provider anything.
  The page opens mid-turn, says how fresh its numbers are, re-reads every
  minute while it is open and at once with `r`, keeps the last numbers if a
  refresh fails and shows them at once when you open it again, and fits a
  short terminal by folding the other subscriptions to one line each.
  API-key providers bill per token and are not listed, and with no
  subscription signed in `/usage` says so in a toast (`docs/usage.md`).

### Changed

- **Sessions start in auto mode.** The permission mode used to start at
  `manual`, which stopped the turn for every file change and every command.
  A new session now starts in `auto`: file changes run without asking, and a
  command your allowlist doesn't cover goes to the auto mode classifier,
  which runs it, blocks it, or asks you when it can't decide. Each command it
  reviews is one request to your provider. The footer's right edge says
  `auto`, and Shift+Tab still cycles the modes; from `auto`, one press is
  `master` and two are `manual`. A project where you picked `edit`, `auto` or
  `master` keeps it. Earlier versions never saved `manual`, though, so a
  project left in `manual` starts in `auto` now; switch it back with
  Shift+Tab and it stays. To keep asking everywhere, launch with
  `ALTER_ZERO_PERMISSION_MODE=manual`. It takes any mode name, sets the mode
  for that launch, and is never saved (`docs/permissions.md`).
- **A long command's header stops at two rows.** A `Bash(…)` header shows up
  to 160 characters of the command, and in a terminal narrower than about
  ninety columns they spilled onto a third row that held only the end of the
  cut, often part of a word (`scripts/parallel_se…)`). The header now ends on
  its second row with `…)`. Wider terminals show what they did before, and
  Ctrl+O still shows the whole command. Every tool's header follows the same
  rule, so a long file path or MCP call is cut the same way (`docs/tools.md`
  *Long headers*).

### Fixed

- **A thought cut short by Esc keeps its duration.** Pressing Esc while the
  model was thinking settled the thought as `Thought for 0s`, however long it
  had been thinking. It now says how long the model actually thought.
- **A connection lost in the middle of a reply no longer ends the turn.** When
  the network dropped while a reply was streaming — Wi-Fi changing, a VPN
  reconnecting, a laptop waking from sleep — the turn died on `request
  failed: request or response body error: error reading a body from
  connection: Connection timed out (os error 110)`, or a reset, however far
  into a task it was. Now the reply starts over: what had streamed of it is
  taken back off the screen, a toast says the connection was lost, the status
  line shows `retrying 1/3`, and the request is sent again, waiting for the
  network first if it is still gone. The reply then streams once, whole.
  Subagents start over the same way, and hand back only the reply that got
  through. A reply that keeps dropping still stops after the attempts the
  `/settings` **Error retry** row allows (`docs/offline.md`).

## [0.16.0] - 2026-10-25

### Added

- **`/context` shows what fills the context window.** The footer's gauge says
  how full the window is; `/context` says what is filling it. The page breaks
  the window into the system prompt, the built-in tools' schemas, each MCP
  server's tools, the project's `AGENTS.md`, the skills and agent-type
  listings, any secrets' names and the conversation itself, each with its
  tokens and its share, over a bar of the whole window in the same colours,
  each category as long as its share and growing as it does, with the free
  space and the auto-compact reserve at its end. ↑/↓ pick a
  row and the detail beside it says what it is made of: the tool that costs
  the most, the file, the skill, or how the conversation splits between what
  you typed, your shell commands, the app's own notices, replies, tool calls
  and tool results. Under it is what the provider reported: the last
  request's tokens in and out, how much of it was read from the prompt
  cache, and the totals since launch. It opens mid-turn too, keeps counting
  while the turn runs, fits a terminal of any height by narrowing its list
  to the rows around the highlight, and inside a subagent's session view
  shows that agent's own window. Ctrl+D shows the raw context behind the
  numbers, and Esc closes it (`docs/context-usage.md`).
- **`/login` can connect a local model, and tests it before saving.** `/login`
  now offers three ways in: a subscription, an API key, or **Use a local
  model**. The third lists the model servers you run yourself: Ollama, LM
  Studio, and any keyless server in your own `providers.toml`. Pick one and
  enter its address. `localhost:1234` is enough, and an empty field uses the
  address already in force. Enter tests the connection by listing the
  server's models the way `/model` will, and nothing is saved until the test
  passes. If the server isn't running, the host is mistyped, the port answers
  as something else or the certificate isn't trusted, the page says so and
  what to check, and you can fix the address and try again. A server set to
  require a token asks for it on the same page. A passing test saves the
  address, and any token, to `~/.alter-zero/.env` and says how many models it
  found. If your shell exports that variable with another value, the
  exported one takes precedence, so instead of confirming, the page tells you
  which variable to unset (`docs/local-models.md`).
- **LM Studio is a built-in provider.** It connects through LM Studio's
  OpenAI-compatible server. Its models are listed from LM Studio's own
  catalogue, so `/model` shows each model's name, the context length it is
  loaded with and whether it accepts images, and leaves out embedding models.
  An LM Studio older than 0.4, which has no such catalogue, is listed through
  `/v1/models`. A model that isn't loaded yet shows no context gauge rather
  than its maximum, since LM Studio loads it at a setting it doesn't report.
  A prompt longer than the context a model was loaded with ends the turn
  with how to raise it (`lms load <model> --context-length 32768`), and a
  server that starts requiring a token sends you to `/login`. A server set
  to require authentication takes its token from `LM_API_TOKEN`
  (`docs/local-models.md`).
- **A running subagent shows what it is saying.** Its row under the
  `● Agent(…)` cell used to name only its calls (`⎿ Bash: …`, `⎿ Write: …`).
  While the agent writes, the row now shows its words, `⎿ Agent: Checking the
  recent events next.`, taken from the newest paragraph of its text. The row
  keeps showing them until the agent starts its next call
  (`docs/agent-progress.md`).
- **`agentoutput` reports what the agent said along the way.** Text the
  agent wrote before going on to more work is listed as an `Agent: …` entry
  in its place among the calls. The lead now reads what the agent has found
  and what it plans next, not just which commands it ran. Each entry is kept
  whole up to 2,000 characters, and `agentkill`'s report includes them too.
  A waiting `agentoutput` streams the entries into its cell as they arrive,
  along with the messages the agent reads.

### Changed

- **The local Ollama moved from Use an API key to Use a local model.** It
  never took a key. Its page now tests the address before saving it, and an
  empty Enter re-tests the address already saved instead of resetting it to
  the default. Ollama Cloud, which does take a key, stays under Use an API
  key.
- **`/model` with nothing set up now says `No provider set up yet — run
  /login to add one`**, instead of asking for an API key that a local model
  doesn't use. `/login`'s entry in the `/` palette and the offline demo's
  closing line now name all three ways in.
- **A `[providers.lmstudio]` block in your own `providers.toml`** (as the
  0.15.0 docs suggested) now adjusts the built-in LM Studio instead of adding
  a second one. Connect it once under `/login` → Use a local model, or delete
  the block.
- **A stopped local server is reported instead of waited out.** When a
  keyless server on this machine refuses the connection (LM Studio, or a
  llama.cpp or vLLM block in your own `providers.toml`), the turn now ends
  in seconds with `Nothing is answering at 127.0.0.1:1234 — is LM Studio's
  server running?`. It used to show `Waiting for internet…`, which was
  wrong. A stopped Ollama already behaved this way. A provider that takes a
  key keeps the wait, even on localhost (`docs/offline.md`).
- **Keyless providers' requests no longer carry prompt-cache markers.** A
  model named `qwen/…` or `Qwen/…` on a server you run (LM Studio's
  `qwen/qwen3-8b`, a vLLM repo id) was sent OpenRouter's `cache_control`
  breakpoints, which only a hosted service that bills for caching uses
  (`docs/prompt-caching.md`).
- **Read, write and edit cells show long lines whole.** A line that wrapped
  past three rows used to stop on its third row with a `…`, so the end of a
  Markdown paragraph, a long string or an HTML line never showed in the
  cell. Every line now wraps to its full length. The cell still shows about
  ten rows before `… +N lines (ctrl+o to expand)`: it starts lines while it
  has room and finishes any line it starts, so a long line near the end of
  those rows makes the cell taller by the rest of that line. A file being
  written shows its newest ten rows as it streams, so the text arriving at
  the end of a long line is on screen as it comes in (`docs/long-lines.md`).

### Fixed

- **The Kali container builds while a Kali mirror is down.** Kali's
  redirector, `http.kali.org`, hands each file to a mirror it picks, and when
  it picked one that had stopped answering, `docker/build.sh` failed with
  `Unable to fetch some archives`, on Docker and Podman alike. apt in the
  image now still asks the redirector first, and fetches any file its pick
  cannot deliver from `kali.download`, Kali's Cloudflare mirror. That holds
  for the build and for every `apt install` in the container
  (`docs/docker.md`).
- **`agentoutput` lists a message the agent read where it read it.** A
  `— message received —` mark could appear ahead of a call the agent had
  made before reading the message, when the agent ran ahead of the thread
  keeping its record — a quick call, or a busy machine. Marks are now placed
  in the order the agent worked (`docs/agent-progress.md`).
- **An error a server reports inside its reply now ends the turn with that
  error.** A stream frame that was only a message (`data: "…"`), or an
  `{"error": "…"}` naming its error by a string, was skipped, so the turn
  ended with no reply and no error. LM Studio reports a prompt longer than
  its loaded context this way (`docs/local-models.md`).
- **A model listing with no models list in it is an error, not an empty
  provider.** A server answering `/models` with 200 and an error object
  showed in `/model` as having no models and no reason; it is now marked
  unavailable with the server's own words (`docs/user-providers.md`).
- **A subagent's answer is no longer lost when your message starts it
  again.** If you messaged a subagent while it wrote its final reply, it
  picked your message up the moment that reply was done — but when the main
  agent was waiting on it with `agentoutput`, the wait went on to report the
  new run's answer and threw the first one away, the answer to the task the
  main agent had given. The report now carries that earlier answer after its
  own, marked as the one that came first (`docs/agent-tools.md`).
- **The main agent hears when you bring a subagent back.** Messaging a
  subagent that had failed, finished or been stopped starts it working again,
  but the main agent only learned of it once that run ended — until then it
  went on believing the agent had failed, free to redo its work or launch a
  replacement. It is now told the moment your message starts the run: the
  agent is running again at your request, with your message quoted, and its
  answer still arrives as a notice when it finishes. The conversation shows it
  as `Agent "…" was resumed by user`. If the main agent learns how that run
  ended before it reads the note — from `agentoutput`, or from an `agentkill`
  that stops the agent or finds it already done — the note is dropped, so it
  is never told the agent is running after it has stopped. A message reaching
  an agent the instant its run ended — a Tab follow-up, or one sent while the
  main agent waited on it — could also start the next run before the app saw
  the last one end, hiding everything the new run did and keeping its answer
  from the main agent; the app now takes that end in first
  (`docs/agent-tools.md`).
- **Code generation retains less RAM.** The warm Ctrl+O transcript packs its
  text and styles and expands only visible rows, preserving complete output,
  syntax colours and fast opens. File rewrites use a 2 MB diff table in place
  of the former roughly 8 MB table, with identical matching and tie choices.
  Request snapshots share immutable tool arguments instead of copying generated
  source, and refreshing the live transcript releases discarded style entries.
  An offline CLI stress probe and memory regression tests cover these paths
  (`docs/memory.md`).

- **The npm launcher's fallback catches signals before starting the binary.**
  A signal sent as a fast child started could kill the launcher before its
  handlers were installed, leaving the child running. The handlers are now
  installed before spawning, including for `SIGQUIT`.

- **Ctrl+O leaves one blank row after a thought.** When a model's reasoning
  ended on blank lines, the transcript showed three blank rows between the
  expanded thought and the next cell, and reasoning that opened on a blank
  line lost its `⎿` corner. Blank lines at the start and end of a thought are
  no longer drawn; the breaks between its paragraphs stay.

## [0.15.0] - 2026-10-20

### Added

- **`flaredantic` joins the built-in skills.** Share localhost or test webhooks
  with the external `flare` CLI: Cloudflare HTTP by default, deliberate Serveo
  TCP, or Microsoft with anonymous-access and existing-port checks. The editable
  `SKILL.md` and reference guide public-exposure checks, tracked sessions,
  local/public verification and cleanup. No native tool or dependency is added,
  and loading the skill runs no commands or tunnels. Existing edits
  survive, project skills take precedence, and `ALTER_ZERO_SKILLS_DIR` overrides
  receive no built-ins.

- **A file streams into its `Write` cell while the model writes it.** The
  cell used to appear only once the model had finished generating the whole
  call, so a long file meant a long wait with nothing but the token count
  moving. Now `● Write(path)` goes up as soon as the model starts the call,
  and the file appears in it line by line, numbered and syntax-highlighted
  like the finished cell. While the content arrives you see the newest ten
  rows, with the newest line at the bottom and a `Writing N lines…` count
  above. Once it has all arrived the cell shows the first ten rows with the
  `… +N lines (ctrl+o to expand)` hint, which is the same view the finished
  cell keeps, so nothing jumps when the file is written. Ctrl+O shows the
  whole file as it streams. This works with every provider, in a subagent's
  session view, and in the offline demo (`docs/write-streaming.md`).

- **Add providers of your own in `~/.alter-zero/providers.toml`.** Any
  OpenAI-compatible API can be added with a few lines, and it shows up in
  `/login` and `/model` beside the built-in providers
  (`docs/user-providers.md`).

### Changed

- **Inline pages no longer pad their frame with blank rows.** Every page
  that opens in place of the input box used to leave an empty row under its
  top rule and another over its bottom rule. That covers `/model`, `/login`,
  `/settings`, `/theme`, `/mascot`, `/spinner`, `/skills`, `/hooks`, `/mcp`,
  `/trust`, `/secrets`, `/export`, `/donate`, the ↓ shell manager, the
  permission prompt and the `AskUserQuestion` modal. Those two rows are gone:
  the search line or title now sits right under the top rule and the hint
  right over the bottom one, so each page gives two rows back to the
  conversation above it. The blank rows between a page's sections stay
  (`docs/view-flow.md`).
- **`/theme` shows its preview beside the list, the way codex does.** On a
  terminal 71 columns or wider, the sample conversation now sits to the
  right of the theme list instead of under it, so the whole picker fits in
  eighteen rows; a narrower terminal still stacks it under the list. The list
  reads like `/mcp`'s: `❯` marks the highlighted theme, and a dim `↓ 1 more
  below` or `↑ 1 more above` row says what is scrolled out of view, in
  place of the `(1/11)` counter. The preview opens on the theme's name in
  bold over a short description, and the hint now starts with `↑/↓ to
  navigate`. On a terminal too short for the whole picker, the preview is
  left out and the list shows three themes at a time, so the search line,
  the theme names and the hint stay on screen instead of scrolling away
  above the preview (`docs/theme.md`).
- **`/mascot` and `/spinner` lay their previews out the way `/theme` does.**
  The banner preview in `/mascot` and the live status line in `/spinner` now
  sit to the right of the list on a standard terminal (56 columns or wider
  for `/mascot`, 72 for `/spinner`) and stack under it on a narrower one.
  Both lists read like `/theme`'s: `❯` marks the highlighted entry, the
  `(n/total)` counter is gone, the preview opens on the entry's name in bold
  over its description, and the hint starts with `↑/↓ to navigate`. Laid
  side by side, `/mascot` fits in twelve rows and `/spinner` in fifteen.
  Three spinner descriptions were shortened so every one reads whole beside
  the list on an 80-column terminal (`docs/mascot.md`, `docs/spinner.md`).
- **`/skills` opens on a title and a count, and marks what is on.** The menu
  now starts with a `Skills` heading over a line like `6 skills · 5 enabled`,
  the way `/hooks` and `/mcp` open, and each skill reads `✔ enabled` or
  `◯ disabled`, so the ones that are on stand out down the list. The count is
  of the installed skills, not the search results. The note saying skills are
  off for the session now sits under the count instead of between the search
  line and the list. On a terminal too short for the whole menu, a long
  description is first cut to one row, then left out (and on a shorter
  terminal the heading too) while the list shows three skills at a time, so
  the search line, the skill you are on and the hint stay on screen instead
  of scrolling away, and the menu no longer jumps between the two layouts as
  you move past a long description (`docs/skills.md`).
- **`/settings`, `/mascot`, `/spinner`, `/model` and `/login` keep what you
  are choosing visible on a short terminal.** Each needs fifteen to twenty
  rows; on fewer, the row you had highlighted and the search line used to
  scroll off the top. Now what the choice doesn't need goes first — a long
  `/settings` description is cut to one row, then the descriptions, the
  counter, the `/mascot` and `/spinner` previews and `/login`'s note about
  where keys are saved are left out — and the list shows three rows at a
  time, with `↑ N more above` and `↓ N more below` rows naming the rest, so
  the search line, the highlighted row and the hint always stay on screen.
  `/model` keeps the highlighted model's full name under the list. The
  `/settings` values and the `/spinner` glyphs stay lined up in one column
  as you scroll (`docs/view-flow.md`).
- **`/donate` and `/secrets` keep the highlighted entry on screen on a short
  terminal.** On `/donate`, the addresses you are not on fold down to their
  one-line labels while the highlighted one keeps its box and its networks,
  then the title goes, and on a shorter terminal still the highlighted
  address shows alone under its numbered label; the caution and the hint
  stay. A long `/secrets` list shows three secrets at a time around the
  highlighted one, with rows naming how many more are above and below, then
  drops its title and, on the smallest terminal, those rows too
  (`docs/donate.md`, `docs/secrets.md`).
- **The agent's multiple-choice questions keep the question on screen on a
  short terminal.** The question used to scroll off the top, often with
  the first options. Now the option descriptions are shortened and then
  left out, the options show three at a time around the highlighted one,
  and the row of question tabs goes last, so the question, the option you
  are on and the keys stay visible. A question with code previews drops
  the notes line and shortens the preview first (`docs/ask.md`).
- **The pickers keep their search line on a very short terminal.** Below
  about nine rows, `/theme`, `/skills`, `/settings`, `/mascot`, `/spinner`,
  `/model` and `/login` used to scroll the search line off the top, and with
  it what you had typed and the cursor, and then the highlighted row. Now
  they give up the `↑`/`↓ N more` rows, the borders and then list rows one
  at a time instead, so the search line stays at the top with the
  highlighted row and the keys under it, down to the smallest terminal. A
  search that matches nothing keeps what you typed on screen the same way
  (`docs/view-flow.md`).
- **Replies render their markdown the way codex does, with no stray
  markers.** A heading wrapped in emphasis, like `## **Top 10 PHP
  Frameworks**`, now reads `## Top 10 PHP Frameworks`. Bullets show `•`
  instead of the model's `-`, `*` or `+`, task items show `☐`/`☑`, and an
  ordered list counts from its first number, so `1.`, `1.`, `1.` reads 1, 2,
  3. Nested lists sit four columns per level, and a sub-list indented only
  two spaces under `1.`, or by a tab, still nests. Text under an item hangs
  under it, including a lazy unindented line, a second paragraph or a code
  block. A quote is green, as in codex, and can hold a list (`> - item`
  shows a bullet) or a heading. Blocks are set one blank line apart even
  when the model left none, a run of blank lines collapses to one, a loose
  list closes up, and an item that wraps onto a second row gets a blank line
  before the next, while a quote, heading or table right under an item's
  text stays against it. `---` right after a line of text draws a rule
  instead of showing the dashes (`docs/markdown.md`).
- **The live thinking block shows three lines, not five.** While a model
  thinks, the `● Thinking…` block above the input box now keeps only the
  newest three rows of its reasoning, so a long thought takes two fewer rows
  of the screen. Rows are counted as they appear on screen, so a line that
  wraps onto two rows uses two of them. The whole thought is still in Ctrl+O,
  while it streams and after it settles (`docs/thinking-stream.md`).
- **A failed command's cell no longer shows its exit code.** A `Bash(…)`
  call that failed used to open its output with an `Error: Exit code 1` row
  (or `Error: killed by signal`), so `false` showed that row over
  `(no output)`. The cell now shows only what the command printed, as it
  already did for a command that succeeded, and the red bullet is what says
  it failed. The exit code still goes to the agent with the output, so it
  knows the command failed and with which code, and Ctrl+D still shows it
  (`docs/tool-streaming.md`).

### Fixed

- **Ctrl+V pastes a screenshot on macOS.** A screenshot copied to the
  clipboard (⌃⇧⌘4) lands on the pasteboard as a 16-bit floating-point TIFF,
  and the TIFF decoder behind the clipboard read refuses that shape, so the
  paste reported `no image on the clipboard` for a clipboard holding a
  perfectly good picture. The read now falls back to AppKit's own coercion
  (`the clipboard as «class PNGf»`), which turns any picture on the
  pasteboard into a PNG whatever flavour the app that copied it chose. Cmd+V
  still does not work and cannot — the chord belongs to the terminal's own
  Paste menu — so the binding is Ctrl+V, and a terminal that does forward
  Cmd+V now pastes instead of typing a stray `v` (`docs/image-paste.md`).
- **A pasted picture no longer carries its metadata to the model.** AppKit's
  coercion copies the pasteboard picture's tags along: a TIFF's
  ImageDescription, `Artist` and `Software` land in the PNG's `eXIf` chunk and
  again in an XMP packet, and a photo's GPS and camera tags ride the same way.
  A pasted picture is re-sent with every later turn, so that would have
  reached the provider on every turn of the conversation. The paste now
  keeps only the chunks that draw the picture — its pixels copied byte for
  byte, never decoded — and drops the rest: `eXIf`, `iTXt`, `tEXt`, `zTXt`,
  the ICC profile and any chunk it does not recognise. The tool that reads a
  file you name still sends it as it is (`docs/image-paste.md`).
- **A macOS paste says why it cannot run, instead of failing obscurely.** A
  session that never entered the window server — a daemon, an `ssh` login — has
  no pasteboard to read, and macOS gates a terminal reading it behind
  System Settings → Privacy & Security → Automation. Ctrl+V now says which of
  those it is and names the pane to switch on, rather than reporting a
  clipboard that cannot be opened. Either refusal keeps the way around it:
  save the picture and ask Alter Zero to read its path
  (`docs/image-paste.md`).
- **A paste that finds no picture says why.** `no image on the clipboard` now
  names the two shapes that look like an image and are not — a *file* copy,
  and a web page's selection — and the way around it: save the picture and ask
  Alter Zero to read its path (`docs/image-paste.md`).
- **`/skills` no longer says skills are off when none are installed.** With
  no skills found, the page told you to turn them on in `/settings`, where
  that row can't be switched on until a skill exists. It now shows only where
  to add one (`docs/skills.md`).
- **Bold-italic and escaped markers no longer leak `*` into a reply.**
  `***both***` renders bold italic instead of `*both*` in bold, a closing
  `***` closes both the bold and the italic it ends, and `\*literal\*` shows
  `*literal*`. Emphasis follows CommonMark's rules, with an exception for
  CJK text so `**标题：**内容` is still bold. `<https://…>` links drop their
  angle brackets and HTML entities like `&amp;` decode. A paragraph indented
  four spaces under a numbered item is no longer drawn as code, a code fence
  under a nested item no longer shows its backticks, and an indented fence
  keeps its code where the fence is instead of shifting it right.
- **A long line of unclosed `[` or `![` no longer stalls a reply.** Link
  brackets are paired once per line instead of once per opener, so a 25 KB
  line of them renders in milliseconds rather than over a second.
- **Some Svelte and Scala code no longer freezes the app.** syntect's parser
  could loop forever on a line its grammar kept matching without moving on (a
  block comment spanning lines inside a Svelte `{…}` expression was enough),
  and since highlighting runs on the UI loop, the TUI pinned a core and
  stopped reading keys, before the first keystroke when resuming a session
  that showed such a file. syntect is vendored with the fix until a release
  carries it (`vendor/README.md`).

## [0.14.0] - 2026-10-14

### Added

- **A built-in `web-search` skill searches the web.** Mention `$web-search`,
  or ask the agent to search, and it runs one of the skill's own scripts:
  Exa, Parallel or Tavily through their free hosted search servers, or
  DuckDuckGo, Yahoo, Wikipedia, GitHub, arXiv or Hacker News through Jina
  Reader. The agent starts with Exa for most searches, uses Jina for a
  quick list of links or one of those sites, moves on to the next provider
  when a free tier runs out, and can read a page it found. No key is needed;
  an existing `EXA_API_KEY`, `PARALLEL_API_KEY`, `TAVILY_API_KEY` or
  `JINA_API_KEY` lifts that provider's limit and is sent only to it. The
  scripts need only Python 3, nothing to install, and are installed on first
  launch beside the skill, editable and switched off through `/skills` like
  the other built-ins (`docs/skills.md`).
- **Cline as a provider.** Two ways in: an API key from
  [app.cline.bot/dashboard/account](https://app.cline.bot/dashboard/account)
  (`/login` → *Use an API key* → *Cline*) for the pay-per-use models, or
  `/login` → *Use a subscription* → *ClinePass* for Cline's $9.99/month plan,
  which signs in with the same device code the Cline extension and CLI use.
  ClinePass lists the `cline-pass/…` models Cline publishes for the plan, so
  a model it adds shows up without an update. Each model's context window,
  image input and thinking levels come from Cline's API, so the footer gauges
  the context, auto-compaction knows when to run and Ctrl+T cycles the levels
  (`docs/cline.md`).

### Fixed

- **A spinner no longer makes a running command's cell flicker.** While a
  `Bash(…)` or `BashWait(…)` call waited on an `npm` command, or anything
  else drawing npm's `⠋⠙⠹…` spinner, its live cell kept jumping between the
  spinner and `⎿ Running…`, moving the input box up and down a row each
  time. The cell dropped the spinner whenever it came back round to the frame
  the model had last been shown, and could catch a frame half drawn, after
  the spinner had erased its line but before it drew the next glyph. The
  cell now keeps every line the program is still drawing, and reads the
  output only in the pause between two frames (`docs/interactive-shell.md`).
- **A secret's value you type reaches the agent as its placeholder.** With
  `ROOT_PASSWORD` stored, a message saying "the password is password123"
  used to send the password itself to the model; it now says "the password
  is `<secret:ROOT_PASSWORD>`", and so do the message on screen, the
  transcript, the saved session and ↑ recall, while a toast says the value
  was hidden from the agent. The same goes for a value
  typed into a `!` command (which still runs with the real value), a
  message to a subagent, a queued follow-up, an answer to the agent's
  question, the feedback on a refused tool call and a prompt given on the
  command line. A placeholder you type yourself is sent as written
  (`docs/secrets.md`).

## [0.13.0] - 2026-10-10

### Added

- **herdr shows what alter-zero is doing.** Run inside a
  [herdr](https://herdr.dev) pane, the app now reports its own state to
  herdr. The sidebar shows it working while a turn or a subagent runs,
  blocked the moment a permission prompt or a question waits on you, and done
  when it finishes, and herdr's "needs attention" and "finished" notifications
  fire at those moments. A turn that fails on an API error shows as needing
  attention, with the error, until you retry or clear it, rather than as
  finished. There is nothing to install or configure. herdr also learns the
  command that resumes the conversation (`alter-zero --resume {id}`, or a
  fresh `alter-zero` after `/clear`), so a restarted herdr brings the session
  back, and only when `alter-zero` is on your `PATH`. A background worker
  sends the reports with short timeouts, retries any that get lost, and never
  slows the app down. Nothing the agent starts sees `HERDR_PANE_ID` (its
  commands, your `!` commands, hooks, MCP servers), so another agent run
  inside it can't take over the pane, while herdr's own CLI keeps working
  there. `ALTER_ZERO_HERDR=0` turns it off (`docs/herdr.md`).
- **A built-in `yt-dlp` skill guides media downloads without bundling a downloader.**
  On first launch its editable `SKILL.md` is seeded beside the other built-ins;
  the agent can load it on demand for videos, playlists, captions and audio.
  It checks installed CLI tools and available formats, defaults to one video
  unless a playlist was requested, asks before using browser cookies and
  verifies output files before reporting success (`docs/skills.md`).
- **Install with npm.** `npm install -g @linuztx/alter-zero` installs the
  same prebuilt binary as the one-line installer, on Linux (x86_64, arm64)
  and macOS (Intel, Apple silicon). npm downloads only the package built for
  your machine and runs nothing at install time, so it works with
  `--ignore-scripts`, pnpm and Bun too; on Node.js 22.15 or newer the binary
  takes over the `alter-zero` command's process as it starts, so no Node.js
  stays running beside it. On such an install the update notice names
  `npm install -g @linuztx/alter-zero@latest` (or pnpm's, Bun's or Yarn's
  command), and `alter-zero update` points there instead of replacing files
  npm manages (`docs/npm.md`).
- **Hooks gain three of Claude Code's events: `PostToolUseFailure`,
  `StopFailure` and `Notification`.** A tool call that runs and fails now
  fires `PostToolUseFailure`, with the error, and the hook can add context
  or feedback for the model just as `PostToolUse` does for a success. A turn
  that ends on an error fires `StopFailure`, typed with Claude Code's error
  kinds (`rate_limit`, `authentication_failed`, `invalid_request`,
  `server_error`, …), so a hook can match on the kind. A permission prompt
  reaching the screen fires `Notification` with `permission_prompt`, the
  moment you are actually being asked: a prompt waiting behind another fires
  when it opens, and one settled before it opens never fires. It never
  holds the prompt up, and it never lands out of order: notifications run
  one at a time in the order their prompts showed, and the call's next hook
  waits for its notification. Hook scripts written for Claude Code that use
  these events now work here unchanged (`docs/hooks.md`).

### Changed

- **A hook's `session_id` is the conversation you can resume.** It used to
  be the id of the running process, which neither `/clear` nor `/resume`
  changed and which `--resume` could not take. It is now the conversation's
  own id, the one `alter-zero --resume` takes, so a hook that logs it can
  bring the conversation back. `/clear` moves it on, `/resume` adopts the
  resumed conversation's id, and `transcript_path` follows. Payloads also
  carry Claude Code's `scratchpad_dir`, which is how a hook finds the
  session's scratchpad and task output (`docs/hooks.md`).
- **`SessionStart` hooks run as the session opens, in the background.** They
  used to wait for your first message. As in Claude Code, they now start at
  launch, after `/clear` and after `/resume`: you can type at once, and the
  first turn waits for them so their context still reaches the model. Hooks
  still running when their conversation ends are stopped and their output
  dropped. `SessionEnd` now fires when `/resume` switches conversations
  too (reason `resume`), and at quit it fires after the running turn and
  agents have stopped, so none of their hooks run after it
  (`docs/hooks.md`).

### Fixed

- **A hook that leaves a background process running no longer stalls the
  agent.** The process inherited the hook's output pipes, and the app
  waited for them to close, holding up the tool call, the turn or the
  `/clear` for as long as that process lived. Once a hook exits, its output
  is now read for at most one more second (`docs/hooks.md`).
- **Stopping a subagent takes its permission prompt off the screen.** A
  prompt the stopped agent was waiting on stayed up with nobody left to act
  on the answer. Its prompts are now withdrawn, and the next one waiting,
  if any, opens in its place (`docs/permissions.md`).
- **`SessionEnd` no longer fires for a conversation that never started.**
  The offline demo runs no hooks and so never fired `SessionStart`, yet it
  fired `SessionEnd` on `/clear` and at quit, so a session-logging hook saw
  an end with no start. A conversation's end now fires only if its start
  did (`docs/hooks.md`).
- **`UserPromptSubmit` no longer skips your prompt after a background
  follow-up.** A follow-up turn started while hooks were off, or on the
  offline demo, left behind the mark that tells the hook to skip a prompt
  the app wrote itself, and the hook then skipped your next real prompt.
  Your own turns now clear that mark (`docs/hooks.md`).
- **A conversation's first `UserPromptSubmit` names its transcript.** Its
  payload reported `transcript_path` as null, because the conversation's
  file was created only after the hook ran. The file now exists before the
  turn starts (`docs/hooks.md`).
- **Pictures in a herdr pane are drawn as real images.** herdr's panes say
  `xterm-256color` and nothing about graphics, so every picture there fell
  back to coarse half-block characters, though herdr's terminal draws kitty
  graphics. Where the environment names no graphics protocol, Alter Zero now
  asks the terminal at startup, in the same read that already finds the
  cursor, and uses the kitty protocol when the terminal says yes. A terminal
  that says nothing keeps half-blocks, and WezTerm and Konsole, which say
  yes but cannot show these pictures, are recognised by the name they give.
  Nothing is asked under tmux, screen or zellij, or when
  `ALTER_ZERO_IMAGE_PROTOCOL` is set, and anything typed while Alter Zero
  starts still reaches the prompt. GNU screen and zellij are now recognised
  as multiplexers the way tmux is, so an outer terminal's variables no
  longer choose the protocol inside them (`docs/images.md`).
- **A background notice now sits where the model actually read it.** A
  background command that finished while the model was writing its next tool
  call reached the model only after that call's result, but the transcript
  recorded its `[background] … completed` notice in front of the call. So
  Ctrl+D, the rollout and every later request showed the model reading
  "completed (exit code 0)" and then calling `bashsend` into the finished
  session anyway, as if the notice had been injected but never sent. The
  agent now announces each notice as it reads it, and the notice is recorded
  at exactly that point. One it never read is recorded at the end of the turn
  and reaches the model in the next one. Background agents' completion
  notices follow the same rule (`docs/background.md`).
- **A call into a session that has just ended reports how it ended.** When a
  session ended on its own while the model was writing a `bashsend`,
  `bashwait` or `bashkill` to it, the call answered that the session's final
  output "was already reported", before the model had seen any of it. The
  call now reports the exit itself: the output since the model last looked,
  the exit code, and a note that nothing was typed (or nothing stopped).
  The notice that would have repeated it is withdrawn. This works the same
  inside a subagent, whose shells report to its own queue. A call that looks
  at a running session likewise withdraws that session's unread "waiting for
  input" notice, which would otherwise arrive after the answer it asks for
  (`docs/bash-tools.md`).
- **A session's notices belong to the conversation that reads them.** A
  subagent's call naming a session of the main conversation no longer takes
  back the main conversation's notice about it, so the main conversation
  still hears how its own command ended, and the reverse holds too. A call
  that names a session another conversation reads is told how it ended and
  whose it is, instead of "already reported or never existed". A subagent
  that looks at its own session withdraws the stale "waiting for input"
  notice in its queue as well (`docs/bash-tools.md`).
- **The offline demo hands over queued messages and notices where a real
  model would read them.** It used to deliver them right after the first call
  of a parallel batch, inside a round the model never saw them in. It now
  waits for the whole batch to resolve, as the agent loop does
  (`docs/queue.md`).
- **The words an edit changed are readable on their highlight.** In an
  `Edit` cell, the characters that changed sit on a brighter mark, and in
  most themes a comment's grey was as bright as that mark. When the model
  reworded a comment, the changed words disappeared into their own
  highlight: 1.0:1 contrast in Dracula and One Dark, 1.05:1 in Nord and
  Monokai, and under 2:1 in the dark Catppuccin flavours. A changed run's
  colour is now held to at least 3:1 against its mark. A colour that already
  reads keeps it; one that doesn't is lifted toward the theme's text just
  far enough, so a changed comment still looks like a comment. The mark
  colours themselves are unchanged, and so is the rest of the line. This
  applies to the inline cell, the Ctrl+O transcript and the permission
  prompt's preview alike (`docs/inline-diff.md`).
- **The one-line installer runs on macOS under a UTF-8 locale.** `curl … |
  sh` hands the script to `/bin/sh`, which on macOS is bash 3.2 — and in a
  UTF-8 locale that bash reads the byte after a bare `$name` as part of the
  name: `"$dim·"` asked for a variable named `dim` plus the first byte of
  `·`, so with `set -u` the install aborted at the `Release` step, before
  anything was downloaded (a C locale, and dash, bash 4 and up and busybox,
  read it as written). The three expansions now end at a brace, and the
  release tooling's selftest fails if a bare `$name` ever touches a
  non-ASCII byte again (`docs/release.md`).

## [0.12.0] - 2026-10-05

### Added

- **The main agent can work its subagents the way it works a shell.** Every
  agent now has an id, named when it launches, in its result and in its
  completion notice, and four new tools take it back: `agentsend` messages
  an agent — a running one reads it after its current step, and a finished
  one **resumes its conversation** with it, so a follow-up question costs
  one message instead of a fresh agent starting over; `agentoutput` shows
  what an agent has been doing as a summary of its tool calls
  (`Bash(curl -s …)`, one line each) and its final response, and with
  `wait` blocks until it finishes, its cell streaming each call as it
  starts; `agentkill` stops a running agent while keeping it resumable; and
  `agentlist` names every agent of the session. An answer `agentoutput`
  already handed the main agent is not followed by a notice repeating it,
  and finished agents stay resumable — up to the 16 most recent — after their
  roster rows are gone. The id also shows on the agent's Ctrl+O cell
  (`docs/agent-tools.md`).
- **The main agent knows when you talked to a subagent yourself.** A
  message you type into an agent's session view now reaches the main agent
  as yours: the notice of the agent's answer — or a waiting agent's result —
  lists what you sent it, saying it came from you and not from the main
  agent, and `agentoutput` quotes it where it arrived. Before, the answer came
  back looking like part of the main agent's own conversation, and a chat
  with an agent that had finished in the foreground never reached the main
  agent at all (`docs/agent-tools.md`).

### Fixed

- **A running command's cell follows the rows that are still moving.** The
  live `Bash(…)` cell showed the output's last four rows, which for a
  program that redraws in place — `sudo pacman -Syy` downloading its
  databases in parallel — were the bars that had already finished, while
  the ones still moving sat hidden in the `+N lines` count above them,
  visible only in Ctrl+O. The window now ends at the lowest row that changed
  within two seconds of the newest change, so the bars still downloading
  stay on screen and the finished ones are what folds away, the window never
  hides a row it has room for, and the footer counts every hidden row. A command whose newest output is at its end —
  every ordinary command — shows exactly the tail it always did; the
  subagent session view follows the same rule (`docs/tool-streaming.md`).

## [0.11.0] - 2026-10-03

### Added

- **A lost connection no longer fails the turn.** When no connection can be
  made to the provider — the Wi-Fi dropped, a VPN is reconnecting, the DNS
  stopped answering — the request is re-sent every few seconds for as long
  as it takes, and the turn carries on by itself the moment the network is
  back. Meanwhile the status line says what is happening: an amber
  `Waiting for internet…` with how long the host has been gone, over a row
  naming the host and counting the attempts. Esc still interrupts, and a
  message that never got through comes back to the composer. A provider that
  answers badly keeps the bounded `/settings` **Error retry**, which at `0`
  turns the wait off too; a local Ollama that is not running still says to
  start it (`docs/offline.md`).

- **A question nobody answers no longer stalls the agent.** When the agent
  asks you something and no key is pressed for ten minutes, the question
  closes unanswered and the agent keeps working: it is told you are away,
  uses its best judgment, and states what it assumed in its reply. Any key
  starts the wait over, so you are never timed out mid-answer, and a
  `Timeout: 9:41` chip in the question's bottom border counts it down, amber
  in its last minute. Answers you gave before stepping
  away still count. Set the wait — 5 minutes to an hour, or never — with the
  new `/settings` **Ask timeout** row, or `ALTER_ZERO_ASK_TIMEOUT_SECS`
  (`docs/ask.md`).

- The Kali container includes Node.js and npm by default and declares TCP
  ports 22, 80, 3000, 5000, 8000 and 9000–9009 alongside 8080/8888. Host
  publishing stays limited to loopback ports 8080/8888 unless configured with
  `docker/run.sh --port`. No additional services are started.

- **Arch Linux packages on the AUR.** `alter-zero-bin` installs the prebuilt
  release binary in seconds, verified against the release's checksums, and
  `alter-zero` builds the tagged release from source with Arch's own Rust and
  runs the test suite. Both cover x86_64 and aarch64, and each replaces the
  other, so only one is installed at a time. Update them through your AUR
  helper (`yay -Syu`, `paru -Syu`) rather than `alter-zero update`, which
  reinstalls over the running binary's own directory (`docs/aur.md`).

### Changed

- **The `/` command palette keeps the highlight centered.** Scrolling the
  slash-command list now works like the `/model` and `/resume` pickers:
  once the highlight reaches the middle row it stays there and the list
  scrolls under it, so the commands above and below it remain visible. It
  slides to the top or bottom row only at the ends of the list. Previously
  the highlight was pinned to the bottom row once the list began to scroll,
  hiding every command after it. On narrow terminals, where descriptions wrap
  onto several rows, the window balances the rows shown above and below the
  highlight (`docs/design.md`).

## [0.10.0] - 2026-09-30

### Added

- **Jina Reader ships as a built-in skill.** Mention `$jina-reader` with a
  public webpage or PDF URL to read it through Jina Reader using curl. It
  covers Markdown, text, HTML, JSON and screenshot links, works without a key
  for basic access, and supports optional `JINA_API_KEY` authentication. Like
  `skill-creator`, it is installed on first launch, preserves local edits and
  can be disabled through `/skills`; custom skill-directory overrides remain
  untouched. Loading the skill itself makes no network request
  (`docs/skills.md`).

- **The agent knows which user it runs as.** The environment block in its
  system prompt gains a `User` line — `User root`, `User linuztx` — so it
  knows whether it is root before it reaches for `sudo`. Root is decided by
  the user id, never by a name: a root account under another name reads
  `toor (root)`, a leftover `$USER=root` cannot make an ordinary user look
  like root, and an account with no name reads `uid 1000`. Subagents carry
  the same line (`docs/environment.md`).

### Changed

- **Shorter, clearer skill-tool guidance.** The description tells the model
  to load a matching or mentioned skill once and reuse its instructions while
  they remain in context. It removes conflicting advice that required another
  tool call whenever mentioning a skill.

### Fixed

- **Repeated skill calls no longer duplicate instructions in context.** The
  executor returns a short "already loaded" reminder without rereading
  `SKILL.md` or appending its body, even when the model repeats a call within
  the same batch. Detection follows each agent's actual context across turns,
  resumed sessions, and subagent continuations; each new subagent can load
  its own copy. Compaction, clearing, or backtracking permits a fresh load
  when the original instructions are gone. Failed loads remain retryable,
  disabled skills remain unavailable, and name aliases, hook-rewritten calls,
  and secret-masked directory headers are handled (`docs/skills.md`).
- **Each account gets its own temp directory where `/proc` is missing.**
  The session's scratchpad and background output live under
  `alter-zero-{uid}`, and the uid was read from `/proc/self`, which answered
  0 wherever `/proc` is absent: on a Linux sandbox without it every account
  shared `/tmp/alter-zero-0`, where a second account could not create its
  session. The uid now comes from the kernel's effective uid on every
  platform (`docs/background.md`).

## [0.9.0] - 2026-09-29

### Added

- **`/secrets` — credentials the agent uses but never sees.** Store a
  secret — a name, a value and a line of context — on a new page, and the
  agent uses it by writing its placeholder, `<secret:ROOT_PASSWORD>`, in a
  command, a file or typed input: the placeholder becomes the value only
  inside the tool that runs, and the value becomes the placeholder again in
  everything the tool reports, the permission prompt's preview and the
  `/diff` review included. The agent is told the names and the context in
  its `<system-reminder>`, never the values, so a session can be recorded or
  shared without showing a password or an API key. A placeholder naming a
  secret that is not stored is refused before anything runs, with the names
  that are, so a typo is never typed at a password prompt or written into a
  config file; and auto mode's reviewer is told what a placeholder is, so
  using one for its own service is not read as credential theft. The page
  masks every value, `secrets.json` is written owner-only, and a `!` command
  expands, refuses and redacts the same way (`docs/secrets.md`).

### Changed

- **Every page's title wears the theme.** The titles of `/hooks`, `/mcp`,
  `/trust`, `/export`, the ↓ shell manager and the `/login` pages are now
  bold and washed in the active theme's banner gradient, as `/donate` and
  `/secrets` already were, instead of one flat colour — so they change with
  `/theme` the way the banner does (`docs/theme.md`).

### Fixed

- **Pacman's progress no longer looks like another question after the
  sudo password, while hidden-cursor menus can still ask.** The cursor's
  position is rejected as a prompt only when it is hidden and accompanies
  a rewrite above the end of live output, or a numeric percentage with a
  progress bar or transfer cue. Erased menu tails do not count as live
  output, and a percentage in a question alone is not a progress bar.
  This covers the paused first 0% frame and rewritten repository status
  lines without treating every hidden cursor as a running command
  (`docs/interactive-shell.md`). Those displays also keep a quiet launch
  or `bashsend` waiting to its exit, next input signal or wait budget.
- **A submitted line still running in Node's REPL no longer looks like a
  fresh prompt.** The REPL keeps its terminal ready for keys while a
  top-level `await` runs. When Linux identifies a supported Node REPL in
  the terminal's foreground group, one line submitted at its prompt is
  held for a new prompt or screen takeover; its own echo and ordinary
  newline-terminated logs are not a new input request. `bashsend` can report
  `Running` and `bashwait` wait for the answer. This is scoped to recognised
  REPL invocations, including supported Node/V8 heap, stack, GC and JIT
  options and `ts-node`/`tsx` launcher aliases resolved through symlinks;
  known compiler entry paths keep their direct matching. Option
  names accept underscore aliases, numeric operands must be attached with
  `=`, and unknown options and application modes remain excluded.
  A silent asynchronous stdin listener can still report `Running`; visible
  questions and kernel-observed reads retain their independent signals
  (`docs/interactive-shell.md`).
- **A password check no longer looks like another password request.**
  A line break or terminal control printed after `bashsend` submits a
  password could revive the old prompt or the terminal's echo-off signal
  while the program was still checking it. Both now wait for a visible
  answer; a repeated retry prompt and a terminal read detected by the
  process probe still report waiting for input.
- **A session still receiving paced keys no longer reports another input
  request.** If a long `bashsend` reaches its wait budget before all keys
  are delivered, its result, `bashlist` and a zero-budget `bashwait` now
  count quiet from input delivery as well as output. The old prompt is not
  reported as waiting while the remaining keys are on their way or have
  only just arrived, and background waiting notices follow the same rule.
  A process probe sampled before intervening output or input is also
  discarded rather than restoring an obsolete input state.
- **Modern GNU `cat` waiting for terminal input is now recognised.**
  Linux can report its input operation as `splice` rather than `read`.
  The process probe now checks the input descriptor and kernel wait channel
  to distinguish a terminal read from a transfer stalled on a full pipe;
  an unavailable or unfamiliar wait channel remains uncertain.
- **Exited helpers no longer look like background work that was stopped.**
  On Linux, an unreaped zombie can keep a command's process group visible
  after all its work has ended. The leftover-process warning now checks
  for live threads, preserving the warning when a worker survives its
  main thread or process details cannot be read. Cleanup is unchanged.
- **A build that compiles in silence is no longer handed back halfway.** A
  `bash` call running `cargo build` came back `Running` about ten seconds
  into a long compile, however long the agent had asked it to wait: cargo
  waits on the compiler's output in a way that, on its own, looks like a
  program that might be waiting for input, so ten quiet seconds ended the
  call and the agent had to wait again. What such a wait is on is now read
  out of the program's own memory, and a program waiting through pipes on a
  child that is using the CPU is counted as working, so the call waits the
  build out — for cargo, make, a Node or Python script driving a compiler, a
  build run under `script`, and anything else that waits on a child process
  doing the work. A program waiting on the terminal itself is never counted
  that way, so a shell or a REPL at its prompt is still seen there while a
  job it started computes (`docs/interactive-shell.md`).
- **A line left open over a program waiting on a child is no longer taken
  for a question.** `Building... ` printed without a newline, then a quiet
  wait on a child process, came back `waiting for input` half a second in.
  That wait is now seen to be on the child's pipes, where nothing can be
  typed, so the call comes back `Running` once the command has been quiet for
  ten seconds.

## [0.8.0] - 2026-09-27

### Added

- **Tips under the spinner.** Once a turn has run three seconds, a dim
  `⎿  Tip: …` row appears under the status line with a key or command worth
  knowing — `Press ctrl+o to see the whole transcript and every tool's
  output`, `Type @ to insert a file path from this directory` — the way
  Claude Code's spinner offers one. A quick answer never flashes one; each
  turn shows the next tip, a long turn gets a fresh one every three minutes,
  and the walk carries on across sessions, so every tip comes round before
  any repeats. The row never lands in scrollback and gives way to the task
  checklist. Turn it off with `/settings` → **Show tips** (remembered per
  user, in `tips.json`) or `ALTER_ZERO_TIPS=0` for a run (`docs/tips.md`).

### Changed

- **The status line's verb changes as a turn runs, and the summary matches
  it.** A turn's `Working…` moves on to the next verb every 30 seconds —
  `Generating…`, `Pondering…`, `Cooking…` — so a long agentic turn gets a
  fresh word each half minute while a quick answer keeps a single one, and
  the next turn picks up where the last left off. When the turn ends, the
  summary is the past tense of the verb the line was showing: `Working…`
  settles as `Worked for 12s`, `Brewing…` as `Brewed for 3m 2s`, instead of
  an unrelated `Done`, `Finished` or `Wrapped up` picked on its own. A
  subagent's session view follows the same rule, and the `/spinner`
  picker's preview line walks the verbs the same way. Resumed conversations
  keep the summaries they were recorded with (`docs/status-indicator.md`).
- **The background manager's page titles match the other menus.** The ↓
  band's `Background` and `Shell details` titles are now the accent colour
  (cyan by default), bold, like the titles in `/hooks` and `/mcp`
  (`docs/background.md`).

### Fixed

- **`gh run watch` and other live displays are no longer reported as
  waiting for input.** A program that switches to the full screen, redraws
  its status every few seconds and reads no key — `gh run watch`,
  `gh pr checks --watch`, a `tput smcup` loop — looked, whenever it went
  quiet between redraws, exactly like a program waiting at a prompt: a
  `bashwait` on it came back within seconds as `waiting for input`, the
  background notice said it was asking a question, and a model that believed
  it killed a command doing exactly what it had been asked to do. Programs
  that take keys on the full screen switch the terminal out of line mode
  first, so a display that leaves it in line mode is now treated like any
  other command at work: a `bashwait` waits for the run to finish instead of
  returning at once, a `bash` call hands it back as running rather than
  waiting, and neither the report, `bashlist` nor a background notice says
  it is waiting for input. On Linux the agent also asks the
  kernel what an event loop is waiting on — every Go, Node and Python
  asyncio program idles the same way — so one waiting on the network, even
  with a prompt-shaped `Fetching... ` left on screen, is no longer taken for
  a question either (`docs/interactive-shell.md`).
- **The Ctrl+B hint under a `bashwait` says what the key does there.** A
  `bashwait` or `bashsend` cell offered `(ctrl+b to run in background)` for
  a command already running in the background; pressing the key only ends
  the wait, so the hint now reads `(ctrl+b to stop waiting)`. A `bashkill`,
  which the key does not affect, shows no hint (`docs/background.md`).

## [0.7.0] - 2026-09-26

### Added

- **Interactive commands.** The agent can now drive programs that need a
  terminal: prompts (`[Y/n]` questions, setup wizards, password prompts),
  REPLs (`python3`, `node`, `psql`), full-screen programs (`vim`, `less`,
  `top`) and arrow-key menus. Every command runs in a terminal of its own,
  and the `bash` call returns as soon as the command exits or stops to wait
  for input; four new tools work a command still running — `bashsend` types
  into it, text and named keys such as `<Enter>`, `<C-c>` and `<Up>`;
  `bashwait` waits on it; `bashkill` ends it; `bashlist` names the ones
  running — reading what it printed (or a full-screen program's screen). Each call
  reports only the lines that are new or changed since the last one, and its
  cell streams them as they come, a progress bar redrawn in place. A
  full-screen program's screen reads as you would see it — boxes drawn as
  boxes even with no UTF-8 locale, columns and indentation intact — and says
  what it highlights, so the agent can tell which item of a `whiptail`,
  `dialog`, `htop` or `mc` menu is selected; `btop`, `ranger`, `tig`, `fzf`,
  `ncdu`, `nvim` and the rest of a 27-program sweep read exactly as tmux
  draws them. A session gets a UTF-8 locale when your environment names
  none, so `btop` starts in a bare container, and keys reach a program one
  at a time, each once it has read the last, as a person's do, so one that
  reads a key per read — `btop` again, `top` — sees every arrow and every
  letter typed into its filter, on a busy machine and behind `sudo` too. A
  program that switches screens and takes a moment to draw its first frame
  (`btop` probing a GPU) is shown once it has drawn it, not as a blank
  screen; a menu drawn on the main screen (`dialog`) keeps showing its screen
  as its focus moves; and the screen's heading quotes the line the cursor is
  on (`"File Name to Write: notes.txt‸"`), so the agent sees a prompt's
  default rather than typing it again. A screen
  that never stops redrawing (`watch -n 0.1`, `top -d 0.1`) answers within
  two seconds rather than holding the call to its timeout, and keys held
  with modifiers — `<C-Left>`, `<S-Up>`, `<M-F7>` — are sent as a terminal
  sends them. Code typed into an editor or a REPL that takes pastes (Vim,
  nano, Python 3.13) arrives as a paste, so its auto-indent can no longer
  turn a function into a staircase, while a shell is still typed to line by
  line, so `python3` and the code for it sent in one call reach `python3`;
  terminal output codes a model slips into its keys are dropped rather than
  typed, and keys it HTML-escapes (`&lt;Esc&gt;`) are still pressed. Keys it
  names the way a program's help does — `^O`, or `F3` and `Esc` without
  their brackets in a full-screen program — are pressed rather than typed as
  text, a `wait` written as `30.0` or `"30"` is accepted like `30`,
  an empty `input` is told that it typed nothing, and a `session_id` with
  other text run into it is answered with the session it names instead of
  being reported gone. A command that leaves a process running with `&` and
  exits tells the agent it was stopped, pointing it at `wait: 0`, and a
  command that ends in `&` starts in the background instead of stopping at
  once. A
  progress bar or a command run under `sudo`, `ssh` or `docker run -it` is
  waited out rather than taken for a prompt — a download under `sudo pacman`
  is one wait, not a dozen — and on Linux the kernel is asked what the command is
  blocked in, so one waiting with no prompt at all (`read`, `cat`) is
  recognised and a busy one that left `Compiling… ` on screen is not taken
  for a question. A password prompt is told by the terminal itself, which
  reads it with echo off — under `sudo` too, where the kernel cannot be
  asked — so the agent hears within half a second that a password is wanted,
  and that only it can type there, so it asks you for one it was not given
  instead of sending you to a terminal you cannot reach; a retry after a
  wrong one no longer leaves it waiting it out;
  what it types there still shows as typed. A password it types is answered
  in the same call — a refusal and the next prompt, or the command's first
  words — rather than with `(no new output)` while sudo is still checking
  it, and a question that comes up while the agent is deciding to wait ends
  that wait too, instead of the wait running out with the question already
  on screen. A call's header names the program it types into
  (`● BashSend(python3 ← print(1)⏎)`), above its permission prompt too and
  on a call you refused. Commands started in the background can be waited
  on, interrupted and ended the same way, and one that stops to ask a
  question while nobody is watching says so: an amber `● Background command
  "…" is waiting for input` line, and a note that lets the agent answer it.
  A session still running shows in the
  footer's shell count, and the ↓ manager shows its live screen; its cells
  end on a dim `Waiting for input · session …` row (`Waiting for a password
  · …` at a password prompt). Typing into a session asks permission like a
  command does — covered by the "don't ask again" rule of the command that
  started it, or approved once for the whole session — and auto mode's
  classifier reviews it; waiting on a session, interrupting it or ending it
  never asks. The agent never guesses a password it was not given: it asks
  you (`docs/bash-tools.md`, `docs/interactive-shell.md`).

### Changed

- **Commands run in a terminal, under `bash`, and are never killed for
  taking long.** The `bash` tool's `timeout` (milliseconds, after which the
  command was killed) is now `wait`, in seconds: how long the call waits
  before it hands the command back still running, as a session the agent
  can wait on again — a long build is no longer lost to a guess at how long
  it takes, and `"timeout": 30` meant as seconds no longer kills a command
  after 30 ms. `wait: 0` replaces `run_in_background`; the old names are
  still understood. Commands run under `bash` where it is installed rather
  than `sh`, which is `dash` on Debian, Ubuntu and Kali — `[[ … ]]`,
  `source` and `{1..3}` work. A quiet command (`sleep`, a link step, a
  `curl` waiting on the network) runs to its exit instead of coming back
  after two seconds of silence as though it were waiting for input. What a
  finished command printed reaches the agent as it was written, tabs and
  trailing spaces included, and a very long output keeps both its start and
  its end, with a line naming the log file that holds all of it — before, a
  plain command kept only its first 64 KB and said nothing of the rest.
  `bashkill` asks a command to stop (`Ctrl+C`, then `SIGTERM`) before it is
  killed, so a dev server or `docker compose up` shuts down cleanly
  (`docs/bash-tools.md`).
- **Progress bars in command output read as one line.** A `bash` command's
  output, a background shell's and a `!` command's are now read the
  way a terminal shows them: a `curl`, `tqdm`, `ffmpeg` or `rsync` progress
  bar redrawn with `\r` reaches the agent once, in its final state, instead
  of every frame it drew run together on one line, and colour escapes are
  gone; tabs and trailing spaces are kept. A running command's cell shows the
  bar moving in place. A background shell's `.output` file still holds the
  output exactly as written (`docs/interactive-shell.md`).
- **Error toasts use a softer red.** A failure toast — `Copy failed: …`,
  `Can't switch to …`, a config file that would not parse — was painted in
  the theme's full error red, the ink of the error bullet and a failed tool
  cell, which made a four-second status line the loudest thing on screen.
  It now wears the theme's red mixed a third of the way toward the dim that
  info toasts use: still red at a glance, but quieter than the error bullet
  (`#F38BA8` becomes `#CA89A4` on the default Catppuccin Mocha). The
  `ansi` theme keeps the terminal's own red, which has nothing to mix. The
  `/skills` picker's session-off note uses the same colour, so it is softer
  too (`docs/toast.md`).

### Fixed

- **Esc during parallel tool calls keeps every call — on screen and in the
  model's context.** When the model ran several tools in one go, an
  interrupt settled only the call at the front of the batch and threw the
  ones still `⎿ Waiting…` away: they vanished from the screen and from the
  conversation, so the next turn's model no longer knew it had asked for
  them. Every call in the batch now resolves as its own red
  `⎿ Interrupted by user` cell, in order, above the `Conversation
  interrupted` notice, and the next request replays the whole round — each
  call with the arguments the model gave it, each answered `Interrupted by
  user`. The same goes for a backend error mid-batch and for a subagent
  stopped mid-batch. This also fixes interrupted cells not reaching the
  screen at all: after Esc on a running tool the pane showed the notice
  alone until something redrew it (`docs/interrupt.md`,
  `docs/parallel-tools.md`).
- **"Don't ask again" on an MCP tool prompt no longer claims to switch to
  edit mode.** Choosing it stored the tool's rule as it should, but the
  footer then read `edit` and a `Mode: edit — file edits run without asking`
  toast appeared, though file edits still asked. The mode is left alone now,
  and the toast names the rule: `Won't ask again for mcp__… in this project`
  (`docs/permissions.md`).
- **`/copy` with nothing to copy is no longer shown as an error.** `No
  agent response to copy` was red, while `Nothing to export` and `Nothing to
  compact` — the same "nothing to act on yet" case for `/export` and
  `/compact` — were dim. Nothing has failed, so it is now a plain info toast,
  raised the same way as those two. A clipboard write that really fails is
  still an error (`docs/toast.md`, `docs/copy.md`).
- **Signing in to Ollama Cloud no longer configures the local Ollama
  provider too.** Both read their key from `OLLAMA_API_KEY`, and a key
  resolving is one of the things that makes a provider configured, so a key
  pasted for **Ollama Cloud** marked plain **Ollama** configured in the same
  keystroke: its row went `✔ configured` in `/login`, the next `/model` open
  fetched `http://127.0.0.1:11434` beside the cloud's list and painted that
  server's refusal in red, and the cloud's key rode as the bearer of every
  request to whatever `OLLAMA_HOST` named. The two providers now read two
  variables: `ollama_cloud` keeps `OLLAMA_API_KEY` — Ollama's own name for
  the hosted API's key, so nothing already stored or exported has to move —
  and the server you run reads `OLLAMA_HOST_API_KEY`, the optional bearer
  for a proxy in front of it. If you had set `OLLAMA_API_KEY` for your own
  server rather than for the cloud, rename it; an unauthorized reply now
  names both variables (`docs/ollama.md`).

## [0.6.0] - 2026-09-22

### Added

- **`/export` — the conversation as plain text, to the clipboard or a
  file.** `/copy`'s sibling over the whole transcript: the command opens a
  two-row page — `Copy to clipboard` / `Save to file` — and the pick writes
  the Ctrl+O page as text, top to bottom — the startup banner it opens
  with, then every message and every tool call's full output — at the
  terminal's width, either to the system clipboard (`/copy`'s own path,
  with the OSC 52 fallback for a headless or tmux session) or to a
  `conversation-YYYY-MM-DD-HHMMSS.txt` in the working directory, never over
  a file already there. Inside a subagent's session view it exports that
  agent's transcript; an empty conversation is a `Nothing to export` toast
  rather than an empty file (`docs/export.md`, `scripts/smoke.sh` Phase
  122).
- **A slow-stream stress rig for the offline backend.**
  `ALTER_ZERO_CHUNK_DELAY_MS` sets the dummy's pause after every streamed
  piece (the twin of `ALTER_ZERO_STARTUP_DELAY_MS`), and a prompt mentioning
  *markdown* plays a new demo: every markdown element the renderer knows —
  headings, inline styles, links, nested and ordered lists, task items, a
  blockquote, two fenced code blocks, a table, a rule — in one long reply
  streamed in token-sized pieces that split markers one character at a time,
  the way a real model's tokens arrive. `ALTER_ZERO_CHUNK_DELAY_MS=400
  alter-zero` then `stream some markdown` watches the pipeline hold still at
  a struggling model's pace; `scripts/smoke.sh` Phase 121 proves it does.

### Fixed

- **`/mcp` no longer parks the cursor on its bottom rule when nothing is
  configured.** A `/mcp` page with no server rows has no highlighted `❯` for
  the hidden cursor to rest on, so it fell to the far corner of the closing
  rule — where a terminal with a cursor-move animation (kitty and kin) flew
  to nowhere on every open. A page without a highlight now rests just past
  its closing hint, the way Ctrl+O, Ctrl+D and `/resume` do; the `/hooks`
  and `/mcp` detail pages and a hookless event's empty state follow the same
  rule, and only a terminal too short to show the hint keeps the corner.
- **A slow model no longer blinks the input box on terminals without
  synchronized output.** Every line a reply committed to scrollback blanked
  the live region before repainting it. Inside a synchronized update
  (DEC mode 2026) that was invisible, but Terminal.app, xterm and older VTE
  terminals render whatever they have parsed when their refresh comes due,
  and a commit frame of a few kilobytes can split across a pty read with
  the clear in the first half — a frame with no box, once per committed
  line, which a model streaming a few tokens a second made a blink about
  once a second. The region is repainted in place now and only the rows the
  previous region left below it are cleared, so no frame ever holds a
  boxless state, bracketed or not (`docs/slow-stream.md`).
- **The input box no longer bounces at a streamed code fence.** A closing
  fence left the streaming strip with nothing to preview, so the strip
  dropped its preview row and gap and the box hopped up two rows until the
  next line's first character arrived; an opening fence streamed a
  character at a time went from a row of prose to no row at all for the
  length of a token, a one-row hop. One frame each at a fast stream, half a
  second on every code block at a slow model's pace. The strip now keeps
  the rows it had until the next content fills them (the same rule keeps a
  table that re-lays out shorter on a narrow terminal from lifting the box),
  so the box holds still between tokens and only ever moves down.
- **Prompt caching across turns, and the token refreshes behind it.** The
  request a new human turn sent used to rebuild every earlier tool call from
  the display history — a parallel batch split into one call per assistant
  message, and fresh `call_0`, `call_1`… ids on the wires that carry an id
  through unrewritten — so the provider saw a different prefix from the one
  it had cached and re-read the conversation at full price from the first
  batch on (measured live: a follow-up turn after a parallel batch read 62%
  of its input from OpenRouter's cache before, 99.9% after). The backend now
  keeps its last
  request and reuses that exact prefix whenever the rebuilt conversation
  matches it — text, images, tool names, arguments and results alike, so a
  rewind, an edit or a compaction still send what they mean — and a blank
  line a model emits before its calls no longer counts as a difference,
  which is what had kept the Claude and ChatGPT wires from ever matching.
  The explicit cache breakpoints (OpenRouter's Anthropic and Qwen routing)
  anchor on the previous request's frontier — a tool result, not only the
  last human message — so a large parallel batch cannot push the previous
  write out of the provider's lookback. Requests that miss the access-token
  cache at the same moment (a batch of subagents, the `/model` fetch beside
  a turn) share one refresh instead of each presenting the same single-use
  refresh token, which retired it for all of them; a rotation from a rebuilt
  config repoints every older alias, and a fresh sign-in forgets every
  cached bearer of the account it replaces. The `.env` key store is written
  atomically through one serialized updater, sign-in and refresh alike —
  created private, written through a symlink to the file it names, never
  replaced with a partial file when the old one cannot be read. And a
  ChatGPT token's cached life comes from the grant's own `expires_in`
  duration rather than the bearer's absolute `exp`, so a clock running ahead
  cannot make every request re-mint (and rotate) the token.
  (`docs/prompt-caching.md`, `docs/chatgpt.md`, `docs/claude.md`,
  `docs/copilot.md`)
- **The cached prefix now survives `/resume`, a backend rebuild and a
  restart.** Every tool round's records keep the provider's own call ids and
  the batch they arrived in, plus each call's place in that batch, so the
  request a later turn derives replays a parallel batch — task calls and
  subagent launches included, in the order the model made them even where
  a subagent group's record landed ahead of the round's ordinary calls — as
  the one message the provider cached, where the fix above could only reuse
  what the running backend still held. A prompt a `UserPromptSubmit` hook blocks no
  longer costs the prefix either. And two sign-in races: signing in again
  no longer waits behind a token refresh in flight (the screen could freeze
  for the whole request timeout, and the refresh could then cache a bearer
  under the credential the sign-in had just replaced), and a refresh that
  rotates the token writes it back only while the store still holds this
  session's own token — never over one a newer sign-in stored meanwhile,
  which used to force the re-login the sign-in had just done at the next
  launch. (`docs/prompt-caching.md`, `docs/context.md`, `docs/chatgpt.md`)
- **`install.sh` reads the latest release off the redirect with wget too.**
  On a machine with wget and no curl the installer asked GitHub's API for
  the newest tag instead — rate-limited per address, and blind to
  `ALTER_ZERO_INSTALL_BASE_URL`, so a fork, or the release tooling's own
  stand-in server, was answered with this repository's newest release and
  then found no such asset where it had been told to look. Both fetchers
  now read the tag off `/releases/latest`'s final `Location`, as
  `docker/build.sh` already did, and the selftest drives the installer
  under a PATH with no curl on it. (`docs/release.md`)

### Changed

- **The agent session view's composer label is a lit chip.** The
  `── {description} ─` label on the top rule of an agent's session view
  used to be dim text embedded in a dim rule — the one row saying the
  composer feeds a subagent rather than the main conversation, and the
  easiest one to pass over. It now rides the rule on the active theme's
  accent under the on-accent ink, the ↓-focused footer chip's dress, so it
  follows `/theme` like everything else (`docs/agent-tool.md`).

## [0.5.0] - 2026-09-20

### Added

- **A headless Kali Linux container** (`docker/README.md`, `docs/docker.md`).
  `docker/build.sh` builds a small Kali Rolling image around the latest
  published release — downloaded and SHA-256-verified by `install.sh`, never
  compiled, so a build is about a minute — and `docker/build.sh ~/projects/site`
  goes on to create a container with that folder as its `/workspace`. It works
  the same with Podman: `--engine podman`. The container runs as root, keeps
  sign-ins, settings and sessions in a volume that outlives it, and publishes
  ports 8080 and 8888 to your machine for whatever you start inside
  (`docker/run.sh --port`, `--bind`, `--no-ports`). The tools are chosen by
  measured size — `git`, `ssh`, `curl`, `jq`, `rg`, `python3`, `nmap`, `nc`,
  `socat`, `whois`, `dig`, `ping`, `traceroute`, `ip`, `ss`, `net-tools` and a
  few more, about 280 MB over the Kali base with no desktop, metapackage or
  compiler — and `--with "PKG …"` bakes in your own. Opening it with
  `docker exec -it -e TERM -e COLORTERM -e TERM_PROGRAM -e KITTY_WINDOW_ID
  -e TMUX alter-zero-kali alter-zero` forwards your terminal's identity, which
  is what draws real pictures in kitty, Ghostty, iTerm2 and WezTerm instead of
  half-blocks; `docker/run.sh --clipboard` forwards the desktop's Wayland
  and/or X11 socket so Ctrl+V can paste a copied image. Telemetry is left
  exactly as it is in any install, and the container reports its distribution
  as `kali`. The container is granted `NET_RAW` — as root, `nmap localhost` is
  a SYN scan, and Docker grants that capability by default where Podman 4.x
  does not, so without it the same image answered `Couldn't open a raw socket`
  on one engine and scanned on the other. It stays one named capability, never
  `--privileged` and never host networking; `docker/run.sh --no-net-raw` drops
  it. `python3` and `pip` come from a virtualenv at `/opt/az-venv` that is
  active by default in your shell and the agent's own commands, so
  `pip install` works out of the box. Kali's system Python is
  marked externally managed (PEP 668) and the image carries no system `pip`,
  so without it a Python package could not be installed at all; the system
  interpreter stays untouched at `/usr/bin/python3`, and pip caches into
  `/var/cache/pip` rather than under `/root`, so a home volume the container
  cannot write does not make every install open with a warning that the cache
  was disabled. The container `docker/run.sh` creates is named
  **`alter-zero-kali`**, with the Linux hostname **`az-kali`**. The virtualenv
  also works in login shells: `bash -l` retains `VIRTUAL_ENV` but loses its
  `PATH` entry, while `su - root` also clears `VIRTUAL_ENV` and `PIP_CACHE_DIR`.
  The shared shell hook restores missing defaults and `PATH`, preserving
  nonempty overrides. Interactive shells get `deactivate` from the image
  rather than the `/root` volume. Recreate the container using the rebuilt
  image to receive these changes while preserving home data.

### Changed

- **Image paste says why it cannot work where there is no display**
  (`docs/image-paste.md`). In a container or an SSH session Ctrl+V has no
  desktop clipboard to read, and it used to answer with whatever a probe for
  an X server ran into, sometimes after a pause. It now answers at once:
  `no desktop clipboard in this session (neither DISPLAY nor WAYLAND_DISPLAY
  is set)`, followed by what works instead — save the image where the session
  can reach it and ask Alter Zero to read its path. A display that is named
  but unreachable keeps its original cause and gains the same advice.

- **The running `Bash` cell shows its own clock and its timeout, whatever
  its output** (`docs/tool-streaming.md`). The live cell's footer reads
  `+18 lines (22s · timeout 1m 50s)`: how long the command has run beside
  the timeout it runs under — the model's own `timeout`, the tool's 2m
  default when it named none — so a long command says how much of its
  budget is left. The clock row is always there now: a command whose
  output fits the window shows a bare `(10s · timeout 10m)` row under it,
  and a command that has printed nothing counts on its `⎿ Running… (10s ·
  timeout 2m)` row instead of sitting on a bare `Running…` for as long as
  it takes. The Ctrl+B hint follows as before; the `!` shell's
  `⎿ Running… (Ns)` row is unchanged, a `!` command having no timeout.
- **A `!` shell command shows its whole output inline**
  (`docs/shell-command.md`). The committed cell used to fold after three
  rows behind `… +N lines (ctrl+o to expand)`, so reading a `! git status`
  or a `! ls -la` meant opening the transcript. Every line shows in the
  conversation now — blank lines kept, long lines word-wrapped, the
  reshaped JSON document whole — with nothing to expand. Output over the
  in-memory cap still stops where it always did, and the dim `…` marker
  that only the Ctrl+O view carried now closes the inline cell too, so a
  cut is visible where the output is read. The model's `Bash` cell keeps
  Claude Code's fold.
- **A running tool's bullet blinks instead of breathing**
  (`docs/tool-pulse.md`). The `●` on a `Bash`, `Read`, `Write` or `Edit`
  cell that is still executing used to ease between two greys once a
  second. It is now Claude Code's running dot: the one resting grey, shown
  for half a second and hidden for the next, the header text holding its
  column while the dot is away, so `Bash(…)` never shifts. The same blink
  runs the live `● Running {n} agents…` tree, a lone `● Agent(…)` cell, the
  `● Calling …` MCP cell and the `● Thinking…` header, all on one clock, and
  it works the same under the `ansi` theme, where the old breath had no
  second shade to move between and stood still. Committed cells and the
  Ctrl+O transcript keep their bullet as before; the `pulse` spinner style
  keeps its breath.

## [0.4.0] - 2026-09-18

### Added

- **Full-screen Git change review with `/diff`** (`docs/diff.md`). Review
  staged, unstaged, and untracked changes in a searchable file browser beside
  the selected file's patch. A partially staged file appears separately for
  the index and working tree, so later edits do not hide staged work. The
  review follows the active theme, with addition/deletion counts, old/new
  line numbers, colored changes, hunk navigation, and horizontal scrolling.
  Tab switches panes; narrow terminals show the focused pane at full width.
  Git reads run in the background, `r` refreshes the snapshot, and Esc, `q`,
  or Ctrl+C returns to the conversation, including replies that finished
  while the review was open. Works from repository subdirectories and linked
  worktrees, including repositories without a first commit. Binary files and
  large previews carry explicit notices. Only opens inside a Git worktree;
  reviewing never stages or changes project files.

## [0.3.0] - 2026-09-17

### Added

- **Device code sign-in for ChatGPT Codex** (`docs/chatgpt.md`). A machine
  with no browser — an SSH session, a container — could not sign in to the
  ChatGPT subscription, since its only flow handed the user a link a browser
  had to bring back to a local port. Enter on the `ChatGPT Codex` row in
  `/login` now asks how to sign in first, `Browser login (default)` or
  `Device code login (headless)`, and the device row runs Codex's own
  device-code flow: a one-time code shown beside `auth.openai.com/codex/device`
  on the same page GitHub Copilot's code lands on, counted down while OpenAI
  is polled for the approval, and the same refresh token stored at the end —
  `/model`, the ✓ marks and the next launch need nothing new. Esc from either
  sign-in page returns to the choice with the row just tried highlighted.
  `ALTER_ZERO_OPENAI_ISSUER` points both flows at another auth server (a
  fork's own, or the smoke suite's local stub, which drives the whole flow
  offline).

### Changed

- **Every speed tier a model lists is a command of its own**
  (`docs/fast-mode.md`). `/fast` was a static palette row that cycled
  standard → every listed tier → standard, and answered `does not support
  fast mode` on a model listing none. The palette now builds one command
  per tier out of the model's own `service_tiers` — `/fast`, `/ultrafast`,
  whatever the record names — listed right after `/model` with the
  backend's own description (`1.5x speed, increased usage`), so a tier the
  backend adds tomorrow is a command the day it is listed and nothing about
  a tier is hardcoded. Each command toggles its tier, codex's way: run it to
  select the tier (`Speed: fast — 1.5x speed, increased usage`, the footer
  wearing the name after the thinking mode), run it again for standard, run
  another tier's to switch straight over. A model listing no tier lists no
  such command — `/fast` typed there matches nothing — and `/help` lists
  whatever the palette shows. `smoke.sh` Phase 117 drives both a model
  listing none and a stub-served listing naming two.
- The OpenAI subscription provider is named **ChatGPT Codex** in `/login`
  and the docs (it was `OpenAI (ChatGPT)`), **its id is `chatgpt_codex`
  and its token variable `CHATGPT_CODEX_REFRESH_TOKEN`** (they were
  `openai_chatgpt` and `OPENAI_CHATGPT_REFRESH_TOKEN`): it is the ChatGPT
  seat reached the way Codex reaches it, and the old spellings read as a
  second OpenAI API-key provider (`docs/chatgpt.md`). Nothing needs signing
  in or choosing again — a token stored under the old variable still signs
  in until the next rotation writes it back under the new one, a
  `config.json` selection or a rollout's `model` record naming the old id
  lands on the provider, an `ALTER_ZERO_PROVIDER` still exporting it pins
  the same provider, and a provider file of your own spelling
  `auth = "openai_chatgpt"` still reads as the sign-in.

### Fixed

- **A picture rewritten in place shows its new bytes.** Ask the agent to
  download a picture, then to turn it black and white: the conversion
  happened, the agent read the file again, and the new inline cell still
  showed the colour version — while Ctrl+O showed the conversion. The
  encoded pictures are cached per placement, and a placement is the file's
  path and cell size, so the same file rewritten at the same size was served
  the entry encoded before the change. An encoding now remembers the file's
  size and mtime it was made from — the two facts the upload caches already
  key on — and a file that no longer matches is encoded afresh
  (`docs/images.md`, *A file rewritten in place*; `smoke.sh` Phase 107d).

## [0.2.0] - 2026-09-16

### Added

- **Fast mode for ChatGPT models** — codex's `/fast`, ported
  (`docs/fast-mode.md`). A model whose ChatGPT listing names a speed tier
  (every model on a signed-in account today: `Fast — 1.5x speed, increased
  usage`, `2x` on `gpt-6-astra`) can be switched to priority processing with
  `/fast`: the request carries `service_tier: "priority"` beside codex's
  `x-codex-routing-hint` header, the footer shows `fast` after the thinking
  mode, the toast repeats the backend's own cost statement, and the choice
  persists per directory beside the model selection (`config.json`'s new
  `speed` blob) and carries across a `/model` switch to another model that
  lists the tier. A model listing more than one tier cycles through each; one
  listing none answers `/fast` with a `does not support fast mode` toast, as
  Ctrl+T does for a non-reasoner. A subagent pinned to another model and the
  auto-mode classifier run at standard speed. Existing installs probe the
  listing once in the background at their next launch, exactly as the
  vision field did when it arrived, and record what they learn.

### Changed

- **A conversation remembers its model.** Every session's rollout now
  records the model it runs on — with the file, and again on each `/model`
  pick, Ctrl+T cycle and capability probe — and `/resume`, `--resume` and
  `--continue` bring that model back instead of the directory's current
  entry. Two alter-zero instances in the same directory can each run their
  own model: a `/model` pick in one still sets what a *new* session there
  starts on, but the other instance keeps the model it has, and resuming
  either conversation later reopens it on the model it was on. An
  `ALTER_ZERO_MODEL`/`ALTER_ZERO_PROVIDER` pin still wins for the run, and a
  recorded model whose provider has no key on this machine is reported with
  a `Can't resume on …` toast rather than silently swapped. The record
  carries the model's speed tier too, so a conversation switched to `/fast`
  comes back on it (`docs/session-model.md`).

## [0.1.2] - 2026-09-15

### Changed

- The `/resume` picker scrolls like the `/model` list: on a list taller
  than the screen the highlighted session rides the middle row, so the
  sessions above and below it stay in view and each ↑/↓ scrolls the next
  one in. It used to pin the highlight to the edge it had crossed, so
  scrolling down showed one new row at the bottom and nothing beyond it,
  and scrolling back up moved the highlight over the rows already on
  screen without scrolling at all.
- The `bash` tool's `run_in_background` now says what the flag is *for* — a
  dev server, a watch build, a full test suite — rather than only how it
  works, and notes that it defaults to false (the `agent` tool's own
  `run_in_background` defaults the other way). And both background launches,
  a command and a subagent alike, now answer with *you will be notified with
  the final output when it finishes* in place of *you will be re-invoked*: a
  result to expect rather than an internal event to brace for. Between them,
  fewer long commands run in the foreground, and fewer rounds are spent
  re-reading the interim output file for a result that arrives on its own.

### Fixed

- Telemetry now reports an update the day it happens. The daily ping names
  the app version, but its once-a-day throttle was keyed on the day alone, so
  the first launch after `alter-zero update` sent nothing until midnight UTC
  — and the collector's `INSERT OR IGNORE` dropped a same-day ping outright
  (answering `204`), so even a forced one left the day's row, and the
  dashboard's Versions panel, on the old version. `telemetry.json` now records
  `last_ping_version` beside `last_ping_day`, a launch on a different version
  pings again, and the collector's `(day, id)` row is an upsert that moves the
  install onto its new version. The install id survives an update, so an
  update is still one user, never a new install. Redeploy the collector
  (`cd telemetry && npx wrangler deploy`); no database migration is needed.

## [0.1.1] - 2026-09-15

### Added

- **Venice as a direct provider.** `/login` → **Use an API key** →
  **Venice** takes a key from your own Venice.ai account, and `/model` lists
  Venice's catalog straight from `api.venice.ai` — the same private,
  uncensored models the Agent Zero API reaches through its proxy, over the
  same request: the thinking mode still drives
  `venice_parameters.disable_thinking`, the session's `prompt_cache_key`
  still pins Venice's implicit prompt cache, and each model's context
  window, vision, and reasoning support are still read off its `model_spec`
  record. Set `VENICE_API_KEY` (or `ALTER_ZERO_PROVIDER=venice` with the key
  in `.env`) to launch on it directly.

### Fixed

- The running `bash` cell's `+N lines (Ns)` footer now counts from the
  moment the command started instead of copying the status indicator's
  turn timer, so a command launched a minute into a turn opens on `(0s)`
  rather than `(60s)`. A subagent's session view counts its own running
  command the same way, from that call's start rather than the agent's
  whole runtime.

## [0.1.0] - 2026-09-13

**Alter Zero Initial Release**

### Added

- **An agent that works in your project.** The model reads files, writes
  and edits them, and runs shell commands through an agentic tool loop.
  Parallel tool batches are announced before they run, command output
  streams live into the conversation and folds into an expandable preview,
  and long-running commands move to the background with **Ctrl+B** (or
  start there), with a manager band on **↓** from an empty composer.
- **Control over what runs.** An inline approval prompt shows the whole
  file, diff, or command before it executes, with "allow once", a session
  or per-project rule, or a rejection carrying your instructions (**Tab**).
  Four permission modes — `manual`, `edit`, `auto` (an LLM safety
  classifier reviews routine commands), `master` — cycle with
  **Shift+Tab** and persist per project. Shell children are detached from
  the terminal so a `sudo` prompt fails fast instead of hijacking the UI.
- **Checkpoints and rewind.** Per-directory filesystem checkpoints snapshot
  the working tree into an isolated git store each turn; **Esc Esc** steps
  back to an earlier message and restores the files with it.
- **Extensibility.** Subagents defined in `agents/*.md` (built-in
  `general-purpose` and `explore`), each with its own context, model, and
  tool allowlist, and an inline session view to chat with a running one;
  skills as `SKILL.md` folders with a `$` mention picker, the `/skills`
  browser, and a built-in `skill-creator`; MCP servers over stdio, HTTP,
  and SSE (OAuth included) managed with `/mcp` and `alter-zero mcp`;
  Claude Code-compatible lifecycle hooks in `hooks.json`; `AGENTS.md`
  project instructions with `/init` to write one; structured task lists
  with a live checklist; mid-turn questions to the user; a per-session
  scratchpad for temporary files.
- **Project trust.** Project-level `.alter-zero/` hooks and MCP servers are
  fingerprinted and inert until approved with `/trust`.
- **Model providers.** OpenAI-compatible Chat Completions (OpenRouter, the
  Agent Zero API, Ollama Cloud), GitHub Copilot by device-code sign-in,
  OpenAI ChatGPT by browser sign-in over the Responses API, Anthropic by
  API key or Console sign-in over the Messages API, and local Ollama over
  its native `/api/chat`. `/login` connects, `/model` picks a model, each
  provider's catalog reports context windows, vision, and reasoning
  support, **Ctrl+T** cycles the thinking mode, and prompt caching is
  requested wherever the provider offers it.
- **Context management.** A footer gauge of the context window, `/compact`
  with automatic compaction past 90%, and the **Ctrl+D** view of exactly
  what the next request carries (including the classifier's own context).
- **A native terminal UI.** Conversation flows into the terminal's real
  scrollback under a pinned composer; streaming Markdown with tables and
  syntax-highlighted code; collapsible reasoning; clickable URLs and file
  paths (OSC 8); inline images in kitty, iTerm2, and sixel terminals with a
  half-block fallback; **Ctrl+V** image paste; the **Ctrl+O** full
  transcript; a readline-style composer with **Shift+Enter** newlines,
  cross-session input history, and **Ctrl+R** search; `@` file picker and
  `!` shell commands; messages that steer the running turn (**Enter**) or
  queue a follow-up (**Tab**).
- **Looks.** Eleven colour themes (`/theme`), six banner mascots
  (`/mascot`), nine spinner styles (`/spinner`), and a searchable
  `/settings` menu, all remembered per directory.
- **Sessions and the command line.** Every conversation is recorded;
  `/resume` opens a searchable picker, `--continue` reopens the latest
  session in the directory, `--resume <id>` a specific one, and a quoted
  `[PROMPT]` argument starts a turn directly. `--help` and `--version` are
  available, as is the `mcp` subcommand family.
- **Telemetry, disclosed.** One anonymous daily ping (install id, version,
  OS, architecture) described in full in `TELEMETRY.md`, shown once at
  startup, and switched off with the **Telemetry** setting,
  `ALTER_ZERO_TELEMETRY=0`, or `DO_NOT_TRACK=1`.
- **One-line install.** `curl -fsSL https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh | sh`
  picks the build for the machine, verifies its SHA-256 against the
  published checksum, and installs `alter-zero` into `~/.local/bin`.
- **Update notice.** Once a day the app asks the repository's releases page
  whether a newer version is out — one request, carrying nothing about you
  — and says so under the banner, naming the release and `alter-zero
  update`, which installs it over the running binary through the same
  checksum-verified installer. Off with the **Update check** setting or
  `ALTER_ZERO_UPDATE_CHECK=0`; `TELEMETRY.md` states the request in full.
- **Release tooling.** A CI workflow running the project's gate (`fmt`,
  `clippy`, `test`, `doc`), the smoke suite, and the release tooling's own
  tests; a release workflow that, on a `vX.Y.Z` tag, verifies the version
  against this changelog, builds Linux (x86_64, arm64) and macOS (Intel,
  Apple silicon) archives with SHA-256 checksums, and publishes a GitHub
  release whose notes come from this file — driven end to end by
  `scripts/release.sh`, which also rehearses a release locally.

[Unreleased]: https://github.com/linuztx/alter-zero/compare/v0.26.0...HEAD
[0.26.0]: https://github.com/linuztx/alter-zero/compare/v0.25.0...v0.26.0
[0.25.0]: https://github.com/linuztx/alter-zero/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/linuztx/alter-zero/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/linuztx/alter-zero/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/linuztx/alter-zero/compare/v0.21.0...v0.22.0
[0.21.0]: https://github.com/linuztx/alter-zero/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/linuztx/alter-zero/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/linuztx/alter-zero/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/linuztx/alter-zero/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/linuztx/alter-zero/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/linuztx/alter-zero/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/linuztx/alter-zero/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/linuztx/alter-zero/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/linuztx/alter-zero/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/linuztx/alter-zero/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/linuztx/alter-zero/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/linuztx/alter-zero/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/linuztx/alter-zero/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/linuztx/alter-zero/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/linuztx/alter-zero/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/linuztx/alter-zero/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/linuztx/alter-zero/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/linuztx/alter-zero/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/linuztx/alter-zero/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/linuztx/alter-zero/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/linuztx/alter-zero/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/linuztx/alter-zero/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/linuztx/alter-zero/releases/tag/v0.1.0
