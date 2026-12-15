# Agent command center

An interactive terminal can show another running conversation and operate
its composer. **←** on an empty composer, **F6** from any screen or
`/agents` opens the command center. It lists live sessions by project, with
a filled bullet for work or a request for input, a hollow one for a ready
session, filters with counts, search, and details for the selection. The
current view and this terminal's home session are distinct. Enter switches.
Esc cancels. From a live view, F6 then **h** returns home, even from a form
or a prompt. The command center and the choice of which session to show
belong to each terminal alone.

## One writer, many terminals

A chat stays in the process where it began. That process owns its backend,
workers, working directory, composer, checkpoint and rollout lock. Every
attached terminal sends keys and bracketed pastes to that same event loop.
Drafts, queued messages, tools, approvals, interrupts and overlays are
shared. Only the owner records changes. A terminal looking elsewhere
continues serving its own chat, so a long turn can finish in the background.
Closing the owner's process ends the live connection. The viewer can
return to its own conversation. No daemon stays running.

This extends the command center in the Codex CLI (the
`codex-rs/tui/src/app/agent_center` views and the empty-composer binding in
`bottom_pane/chat_composer/agents_navigation.rs`). The alternative of
loading the selected rollout would miss drafts and in-flight work and
break [the writer lock](session-lock.md). A separate persistent host would
also need to take over process, shell, credential and clipboard lifetimes.
Direct local connections keep these lifetimes tied to the original TUI.
`/resume` stays the picker for saved conversations.

## Discovery and display

Discovery is scoped to the same OS user and sessions directory. Only a
writable interactive session accepts input. A live instance has its own
identity even before it creates a rollout. No chat contents are published
in a listing on disk. Socket I/O and discovery stay out of the key path,
and an idle terminal has no refresh timer. A round identifies each
attachment so that switching cannot apply an old frame to a new chat.

The command center is a full-screen pager, built from the `/resume`
picker. A live view uses the owner's renderers at the viewer's size.
Styled text, link targets, picture placements and the caret cross the
connection. The viewer draws pictures through its own image store and
terminal protocol. The home conversation continues independently of
this screen. Opening or closing a view must not submit or discard a draft.

## Endpoints and access

`src/tui/live/endpoint.rs` gives each interactive owner a fresh 128-bit
random id. Its registration name starts with the protocol version and a
digest of the absolute sessions directory. The directory selects which
chats appear together, including when `ALTER_ZERO_SESSIONS_DIR` points to
a private set of conversations. It is not an access control boundary.
Treat all processes running as your user as trusted. A process with access
to a live owner can see its screen, type shell commands and approve tools.
Use `ALTER_ZERO_LIVE_SESSIONS=0` to disable both publishing and attaching.
Headless sessions never create a listener.

- On Unix, sockets live in `/tmp/alter-zero-live-<uid>` (0700), separate
  from the scratchpad. A symlink, another owner's directory or one with
  group or other permissions disables sharing. Socket files are 0600.
  Both endpoints check the OS peer uid. A connection refused by a stale
  socket allows its removal.
- On Windows, empty, locked markers in `%LOCALAPPDATA%\alter-zero\live`
  inherit the profile's access controls. Each local-only named pipe has a
  name derived from the marker path. The random id itself stays out of the
  pipe name. The client checks that the marker is locked, the listener
  rejects remote clients and the handshake names the intended instance.

There is no TCP port. Registration is best effort. A startup without a
usable private endpoint omits the hint and `/agents` explains why it is
unavailable. A normal exit removes the registration. A `/worktree` handover
starts a new interactive owner. A `/clear` or a successful resume in place
continues to share the original owner.

## Input and screen updates

`src/tui/live/transport.rs` exchanges length-prefixed messages. A probe
requests just a `LiveSession` summary. The picker refreshes once a second
and on Ctrl+R. Its highlight follows an instance id through title, status
and group changes. No draft is included in discovery. A selected session
must send its first frame before it replaces the current view. Failed or
cancelled switches leave that view available. A missed discovery probe
does not remove an attached chat. Its own connection knows when it closes.

A connection has one ordered keyboard stream in and the latest render out.
A paste travels as one length and its UTF-8 bytes. The remote limit is
8 MiB per paste. A larger paste stays out of the shared composer and the
viewer offers a way back to paste it in parts. On a switch the viewer
sends a detach after the last key and continues accepting repaints until
the owner drains the input. Closing the connection early can lose input
when a repaint races the last keys.

Input arrives on the same fair channel set as the owner's other work.
The ordinary `App::on_key` and paste paths still decide what to do. The
owner can tell whether a Left press edits a field or opens the picker,
and whether Enter or Tab selected `/agents`. Until it answers, following
keystrokes wait at the originating terminal. The same bounded queue holds
a fast selection until discovery completes and keys typed during a switch
until the chosen owner supplies its first frame. During discovery even
Esc follows earlier buffered keys so it clears a search opened in that
same burst. F6 can open the picker immediately while a remote Left is
pending. Its delayed answer cannot open it again. Esc can cancel a pending
switch. If the owner closes unexpectedly, the command center stays open
so input cannot fall through to another chat.

Each attached size has its own incremental stream renderer, a bounded tail
of completed rows, and pager caches. The owner resolves vertical editing
at the sender's width. Page Up and Page Down in the `/resume` list move
the shared highlight by the number of sessions the sender sees. Transcript
movements apply to each window using its own wrapped entry starts and
page height. The saved-chat preview's single worker builds one copy for
each visible combination of width and cell size. A resize or disconnect
frees copies no display uses. The Git review shares a line offset with
enough travel for the shortest window.

The attached screen has no terminal scrollback. When the top of a long
approval or another inline page would flow above it, the Live row shows
`pgup/pgdn scroll`. These keys read the hidden rows on that terminal
alone. Other keys return to the live controls. A change of page or a
resize resets the offset. A reply can also be withdrawn and replaced
while a pager covers it. Like the transcript, the live renderer checks
the actual text prefix before continuing a partial render.

A watch channel lets newer frames replace unpainted ones without building
up a queue of screens. After a resize the viewer waits for a frame at its
new size, or repaints the cached frame if the size already matches. Links and
pictures have process-local ids, so `src/term/shared.rs` sends link
destinations and the original image paths, placements and row offsets.
The owner reserves rows using the viewer's cell size and the owner's
image settings. The receiving viewport interns those references locally.
It draws the picture with the same `ImageStore::stamp` path as any other
alternate screen. An unchanged screen writes nothing. A cursor-only change
needs only the new caret position and visibility.

The local display can cover a conversation or a full-screen pager. While
covered, the home chat still processes its own messages and any attached
keyboards. Scrollback commits queue as they do under Ctrl+O. A resize or
a history replacement marks the cover for a purge rebuild on return.
Other returns flush the queue and preserve terminal scrollback.

## Verification

`scripts/smoke.sh 193` drives the command center phases, 193 through 193g,
in independent terminals using the offline demo. The phases cover draft
and caret sharing, paste, tool approval, live switching during work,
cancellation, owner loss, multiple viewers, half-block and Kitty images,
the read-only notice, two owners viewing one another, mismatched window
sizes, the Git review, context pages and shared question forms. They also
cover previewing and resuming a saved chat together, clearing the shared
chat, fast switches, input bursts and following a subagent through a
streaming table, tool calls and its own queue of messages.
The ordinary smoke phases pin sharing off in
`scripts/smoke/lib.sh` to keep their expected footer widths stable.
