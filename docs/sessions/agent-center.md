# Agent command center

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
the list.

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
