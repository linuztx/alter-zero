# Agent command center

Open **Agent command center** with **←** on an empty composer, **/agents**
or **Ctrl+G**. Ctrl+G also works with a draft, a prompt or a pager open.
The center belongs to this terminal. Choosing another running session
shares control with its original terminal. Both see the same draft and
cursor, replies and tool output, decisions and pages. Home keeps running.

## Design

List live interactive sessions on this computer for the same OS user
and configuration home, including new chats before their first message.
Group by project by default, using the common repository for worktrees
and the working directory outside Git. A picker scoped to one checkout
would hide work in the user's other projects. Saved conversations still
belong to `/resume` (see `docs/sessions/resume.md`).

Each session serves its own conversation. A visitor sends input to its
owner's event loop, the same loop that handles the owner's keyboard.
The owner alone holds the rollout lock and drives the model, tools,
checkpoints, permissions and image files. Replaying the rollout would
miss the draft, in-flight reply and waiting prompts. Giving another
writer the lock would lose updates (see `docs/sessions/session-lock.md`).
Sharing a screen also keeps the owner's theme and the current page.
The receiving terminal paints styled cells and resolves picture and
link placements locally so escape sequences and process-local identifiers
do not cross the connection.

The local switcher always stays reachable. Switching away changes which
session the terminal displays and sends input to. It never forwards
input from a visitor to a third session. A failed attachment or lost
connection stops forwarding and leaves a visible way back, so keys meant
for a vanished session cannot accidentally submit a draft at home.

## Interaction

The full-screen picker follows `/resume`'s title, selected row and
keyed hints. A filled bullet marks work or a request for input, a hollow
one marks a ready session. Tab and Shift+Tab choose a status, Ctrl+G
changes grouping, / searches, ↑ and ↓ select and Enter opens the selected
session. The home session is always a key away with **h** in the list.
Esc backs out. The highlighted session survives a status refresh by
identity. Wider terminals show the selected task's details alongside
the list. The composer footer offers `← for agents` when the key is free.
While another terminal can control the conversation, the footer shows
`● Shared` and counts visitors when there is more than one.

## Local connections

`src/tui/agent_center/local.rs` binds one endpoint for each interactive
session. Its name is a hash of the canonical config home followed by a
fresh, random terminal ID. No title, prompt, path or chat transcript is
written to the directory. `ALTER_ZERO_AGENT_CENTER=0` opts the whole run
out. A headless run never enters this loop. The owner declines discovery
and attachment while showing a conversation held by another writer.
On that copy, the picker initially highlights the live owner when the
locked rollout's conversation ID matches a running session.

- Unix uses sockets under `/tmp/az-agents-<uid>`. The directory must be
  owned by the effective user, mode 0700, and a real directory. Both
  endpoints check the peer's OS credentials. A launcher with different
  real and effective user IDs cannot participate.
- Windows uses local-only named pipes and private registration files in
  `%LOCALAPPDATA%\alter-zero-agents`. Both require the same user and
  matching elevation. Peers prove possession of the registration secret
  with direction-specific HMACs over fresh challenges.
- A registration is only a candidate. Probes check the protocol and
  terminal ID. A refused connection removes a stale registration only
  when its identity still matches. A listener removes its own entry on
  drop. The original process controls the session's lifetime, including
  a `/worktree` handover. A central broker would add an extra process
  without preserving a running model or its locks on owner exit. Use a
  terminal multiplexer if the original process must outlive a terminal.

The OS account is the trust boundary. Other processes running as this
user can control a participating terminal with that terminal's permissions.
A separate config home keeps the pickers apart. It is a discovery scope,
not a security boundary between processes running as the same user.

## Routing

The `AgentHub` lives for one `event_loop::drive`. It handles local
picker keys before forwarding anything to a visitor's target. At the
owner, `owner.rs` injects ordinary key and paste events into
`Session::on_terminal_event`. This is also how two terminals visiting
one another still type into the right conversations. `Action::OpenAgentCenter`
travels back to the keyboard that issued it. The owner pauses input from
that visitor until the picker returns. Ctrl+G is always local.

The discovery job runs only while the picker is open. It probes up to
twelve terminals together and refreshes after a second. Closing or
refreshing the picker cancels the previous job. Each card names the
conversation seen at discovery, checked again when the owner receives
an attach. The visitor waits for the first complete frame before giving
up its previous session. If a refresh removes the highlighted row or
replaces its conversation, the picker asks the user to review the
selection. A timeout, rejected connection or dropped connection also
leaves a notice. Typing, pasting and Enter cannot submit anything during
connection or while a notice is visible. Esc cancels or dismisses,
Ctrl+R refreshes after an error and Ctrl+C closes the picker. After a
successful attachment the visitor follows the owner even through
`/clear` and `/resume` of another writable chat.

`wire.rs` uses a versioned greeting and length-prefixed JSON messages.
A connection has one read loop and one write loop. Neither cancels a
partly read packet to process output in the other direction. A visitor's
input stays in order. On detach it sends a final JSON null after all
queued keys and keeps reading until the owner closes or five seconds
pass. A simultaneous screen write can then finish while the owner queues
the last key. Each frame is complete and encoded once for all
visitors. A slow display may skip intermediate frames. When a burst of
individual keystrokes fills the bounded input queue, only the terminal
reader waits for the writer to catch up. Frames and disconnects still
reach the loop. A stalled write ends the visit visibly. No timer polls
an idle chat.

## Two screens

The owner lays out the chat to the smallest width and height offered
by the attached terminals, reserving one heading row at each visitor.
Changing those bounds follows the same resize and reflow as a terminal
resize. The local picker always occupies the physical terminal. The
visitor offers its physical size, even if someone else is visiting its
own session. This prevents a pair of visits from shrinking the chat
by another heading row each time.

`src/term/mirror.rs` retains the latest screenful of committed lines
only while there are viewers. The seed comes from the same history
tail as a reflow. Commits and purges update it as they happen. A draw
adds the live region and cursor or replaces the whole view with the
owner's pager. `src/term/shared.rs` turns the result into styled runs
before the local image stamp. Pictures travel by absolute path and
reserved geometry with the visible row offsets. The visitor maps them
to local placements, and OSC 8 links to local carriers. Its own
`ImageStore` and terminal backend paint the frame. See
`docs/rendering/images.md` and `docs/rendering/links.md`.

A local picker or visit borrows the alternate screen. Home can still
produce commits, receive keys and open or close its own pagers. Those
paints go to its viewers only. The ordinary return flushes queued
commits. A resize or purge under that cover requests the usual history
rebuild instead. A cursor move alone leaves the text untouched.
The visible visitor screen never becomes a source for another visit.

## Checks

`scripts/smoke.sh 193 193b 193c 193d 193e 193f 193g` exercises live discovery, two-way
draft editing, paste, resize, an interrupt and disconnect, images and
links across directories, the real lock and a live tool decision, a
pair of terminals visiting each other with an additional viewer, and
selection across linked checkouts and a shared `/clear`. The last two
phases run a command in the owner's directory, change a setting, quit
the owner from another keyboard and switch directly between two peers
while delivering a burst of individual keystrokes.
