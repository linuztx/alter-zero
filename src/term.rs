//! A custom inline viewport — the I/O boundary that makes the live region able
//! to **grow**.
//!
//! ratatui's own `Viewport::Inline(h)` fixes `h` at startup (the field is private
//! and `Terminal::resize` reuses it), so its inline viewport can never change
//! height. To get a dynamic, content-anchored live region we own a tiny viewport
//! over a [`CrosstermBackend`], reusing the backend's cell→ANSI `draw`,
//! `append_lines` (scroll the screen up, oldest rows into real scrollback),
//! `clear`, and cursor ops — but tracking the viewport rectangle ourselves so we
//! can re-pin it to a new height every frame.
//!
//! Like `main.rs`, this is an I/O boundary verified by `scripts/smoke.sh`, not
//! unit tests. The *policy* geometry — how tall the live region is, how the box
//! re-pins as it grows, where the cursor lands — comes from pure, tested `ui`
//! helpers ([`ui::live_height`], [`ui::repin`], [`ui::cursor_position`],
//! [`ui::restore_cursor_row`]); the viewport *bookkeeping* (`init`'s anchor
//! math, `write_above`'s multi-screenful scroll plan, `resized`'s re-clamp) is
//! this module's own, smoke-covered like the rest of the boundary.
//!
//! Two operations:
//! - [`InlineViewport::insert_before`] **queues** finished lines for scrollback
//!   above the viewport (codex's `pending_history_lines`); the actual write
//!   happens inside the next [`draw`]/[`reflow`] frame (the private
//!   `write_above`, a port of ratatui's portable insert-before scroll math).
//! - [`InlineViewport::draw`] flushes the queued lines, re-pins the viewport to
//!   its new `height` keeping its **top anchored** (it grows downward in place,
//!   scrolling the screen up only when it would overflow the bottom, and
//!   blanking the rows a shrink vacates), repaints the live region, and places
//!   the hardware cursor — all in **one synchronized update**, so scrollback
//!   growth and the box repaint land as a single atomic frame (no flushed state
//!   ever lacks the box — the streaming flicker; see `docs/architecture/flicker.md`).
//!   A frame the screen already shows, with no line to commit, is not written
//!   at all (`docs/performance/idle-cpu.md`).
//!
//! A frame that has to move rows has the terminal **shift** them, inside
//! margins, rather than write them again somewhere else, so the box is
//! neither moved nor rewritten by a line committed above it. Which rows go
//! where is the pure `moves` module's; a terminal that can't scrolls its
//! whole screen instead (`docs/architecture/flicker.md` *The box is never
//! rewritten*).
//!
//! One block of committed rows is the exception to "written once": the
//! startup banner, which the loop may [`anchor_above`] the live region and
//! then repaint **in place** — its mascot blinks while the conversation under
//! it is empty (`docs/screen/mascot-animation.md`). A row above the region is an
//! ordinary screen row until a scroll carries it off the top, so the repaint
//! is a handful of cells inside the same synchronized frame; what the block
//! may show, and when it must be put back, is the pure `anchor` module's.
//!
//! [`anchor_above`]: InlineViewport::anchor_above
//!
//! The hardware cursor is **hidden for the whole body of every frame** and shown
//! again only at its final prompt seat (each of [`draw`]/[`reflow`] queues a
//! `Hide` right after opening its synchronized update; `paint_frame` queues the
//! matching `Show` after positioning it). codex's rule — the cursor is only ever
//! *shown* where it comes to rest, never left visible while the redraw scrolls or
//! blits it around. That keeps a terminal cursor-trail animation (kitty) from
//! streaking across the screen when a reflow homes the cursor to the top on a
//! resize / `/clear`, or a scrollback commit yanks it up and back mid-stream.
//! A frame that shows **no** cursor ([`ui::cursor_visible`] — a permission
//! prompt's option list, which is a menu, not a text field) simply skips that
//! `Show`, so the frame-start `Hide` stands and the cursor stays away for as
//! long as the options do (`docs/tools/permissions.md`).
//!
//! [`draw`]: InlineViewport::draw
//! [`reflow`]: InlineViewport::reflow

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, Write};
#[cfg(unix)]
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(unix)]
use std::time::{Duration, Instant};

use ratatui::backend::{Backend, ClearType, CrosstermBackend};
use ratatui::buffer::{Buffer, Cell, CellDiffOption, CellWidth};
use ratatui::crossterm::cursor::{Hide, MoveTo, Show};
#[cfg(unix)]
use ratatui::crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange,
};
use ratatui::crossterm::event::{
    Event, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::style::Print;
use ratatui::crossterm::terminal::{
    BeginSynchronizedUpdate, Clear as CrosstermClear, ClearType as CrosstermClearType,
    EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
    enable_raw_mode,
};
use ratatui::crossterm::{execute, queue};
use ratatui::layout::{Position, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};
#[cfg(unix)]
use rustix::termios::{OptionalActions, SpecialCodeIndex};

use crate::app::App;
use crate::images::{self, ImageStore};
use crate::links;
use crate::ui;

mod anchor;
mod backlog;
mod cells;
mod moves;
mod output;
pub mod query;
#[cfg(test)]
mod rig;

use self::backlog::Backlog;
use self::cells::{quiet_blanks, write_cells};
use self::moves::{Floor, Moves};
use self::output::Output;

/// The next paint switches buffers inside its synchronized update.
enum ScreenSwitch {
    Enter,
    Leave,
}

/// A content-anchored inline viewport whose height can change between draws (its
/// top stays put; it grows downward in place).
pub struct InlineViewport {
    backend: CrosstermBackend<Output>,
    /// The full terminal area, `(0, 0, width, height)`.
    screen: Rect,
    /// The live region: full width, `height` rows, anchored by its top row.
    view: Rect,
    /// The live-region buffer last painted, kept so a follow-up [`draw`] at the
    /// same geometry can send only the cells that changed (a one-char edit ships a
    /// couple of cells, not the whole region). Invalidated (`None`) by anything
    /// that moves what's on screen out from under it — `insert_before`, `reflow`,
    /// the overlay, a resize — after which the next draw repaints in full.
    ///
    /// [`draw`]: InlineViewport::draw
    prev: Option<Buffer>,
    /// The last frame painted on the **alternate screen** — the diff baseline
    /// [`draw_overlay`] compares against, so an overlay frame writes only the
    /// cells that actually changed (and an unchanged one writes nothing).
    /// `prev` above is the *inline* live region's baseline and cannot serve:
    /// the two live on different screens, at different areas, and the overlay
    /// entry/exit deliberately clears `prev`. Dropped on every entry, exit and
    /// failed write, each of which leaves the alternate screen in a state this
    /// baseline no longer describes. See [`overlay_updates`] and
    /// `docs/architecture/overlay-repaint.md`.
    ///
    /// [`draw_overlay`]: InlineViewport::draw_overlay
    overlay_prev: Option<Buffer>,
    pending_switch: Option<ScreenSwitch>,
    /// Lines queued by [`insert_before`] awaiting the next frame (codex's
    /// `pending_history_lines`): [`draw`] writes them above the viewport inside
    /// the same synchronized update as the live-region repaint, so scrollback
    /// growth and the box land atomically — never a flushed frame without the
    /// box (`docs/architecture/flicker.md`). Only [`draw`]/[`reflow`]/[`restore`] flush it —
    /// never [`draw_overlay`] — so a commit made while the Ctrl+O / Ctrl+D /
    /// `/resume` overlay covers the inline view simply **waits here**, and the
    /// overlay's return flushes the whole backlog above the live region
    /// through one ordinary [`draw`] (invariant 4: nothing an overlay-covered
    /// turn produced is lost from the terminal, and nothing is written into
    /// the alternate screen). [`reflow`] (a resize / `/clear` / history
    /// rewind) *drops* the queue instead: its purge-rebuilt tail regenerates
    /// everything pending from history.
    ///
    /// [`insert_before`]: InlineViewport::insert_before
    /// [`draw`]: InlineViewport::draw
    /// [`reflow`]: InlineViewport::reflow
    /// [`restore`]: InlineViewport::restore
    /// [`draw_overlay`]: InlineViewport::draw_overlay
    pending: Vec<Line<'static>>,
    /// Set when the screen moved **one-way while an inline modal was open**
    /// ([`ui::region_is_modal`] — the tool-permission prompt): its growth (or
    /// a commit under it) scrolled chat into the terminal's scrollback, or a
    /// [`reflow`] rebuilt the screen beneath it (a mid-prompt resize's purge,
    /// an overlay return whose prompt opened underneath).
    ///
    /// A prompt grows like any other region — the chat above it scrolls into
    /// **real** scrollback, so the user can scroll up and read while it asks
    /// (`docs/tools/permissions.md`). But a scroll is one-way: the collapse back to
    /// the composer cannot refill the rows it vacates, and a plain shrink
    /// would strand the box above a band of blank rows. The loop reads this
    /// ([`modal_scrolled`], consumed by [`take_modal_scrolled`]) on the first
    /// draw after the prompt closes and answers with a purge rebuild — box
    /// flush at the bottom, scrollback rebuilt from history, nothing lost or
    /// doubled.
    ///
    /// [`reflow`]: InlineViewport::reflow
    /// [`modal_scrolled`]: InlineViewport::modal_scrolled
    /// [`take_modal_scrolled`]: InlineViewport::take_modal_scrolled
    modal_scrolled: bool,
    /// The screen row just below the live region as it was last **painted**
    /// ([`paint_frame`] records it; every `scroll_up` carries it along, since
    /// the painted rows move with the screen) — unlike `view.height`, immune
    /// to the between-paint re-syncs of [`set_view_height`]. Read by the loop
    /// ([`painted_bottom`]) to tell a modal region pinned flush at the screen
    /// bottom from one still floating above it (`docs/tools/permissions.md`), and
    /// by [`paint_frame`] itself to blank exactly the rows the previous
    /// region left **below** the one it just painted — the only clearing a
    /// frame does, now that a commit repaints the region in place instead of
    /// blanking it first (`docs/architecture/slow-stream.md`).
    ///
    /// [`paint_frame`]: InlineViewport::paint_frame
    /// [`set_view_height`]: InlineViewport::set_view_height
    /// [`painted_bottom`]: InlineViewport::painted_bottom
    painted_bottom: u16,
    /// Where the last inline frame seated the hardware cursor, and whether it
    /// showed it there ([`seat_cursor`] records it). With `prev`, this is what
    /// lets [`draw`] tell a frame the screen already shows from one it must
    /// write: the same cells under the cursor on the same seat are a frame
    /// with nothing to say, and nothing of it is written
    /// (`docs/performance/idle-cpu.md`). Trusted only beside `prev`: every
    /// path that moves the cursor without seating it, or switches screens,
    /// drops `prev` too.
    ///
    /// [`seat_cursor`]: InlineViewport::seat_cursor
    /// [`draw`]: InlineViewport::draw
    seat: Option<(u16, u16, bool)>,
    /// Whether [`init`] pushed the kitty keyboard-enhancement flags (so the
    /// terminal reports Shift+Enter distinctly from Enter — see
    /// `docs/input/shift-enter.md`). Recorded so [`restore`] and the panic hook only
    /// **pop** the stack when we actually pushed; `false` when the
    /// `ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT` escape hatch is set.
    ///
    /// [`init`]: InlineViewport::init
    /// [`restore`]: InlineViewport::restore
    keyboard_enhanced: bool,
    /// Whether link-marked cells are bracketed with the OSC 8 hyperlink
    /// escape so a wrapped URL opens whole (`docs/rendering/links.md`). Read from
    /// `ALTER_ZERO_HYPERLINKS` at [`init`] (default on; the
    /// keyboard-enhancement pattern). Off, the emitter still strips the link
    /// carrier — the interned id must never paint as a real underline colour
    /// — it just writes no escapes.
    ///
    /// [`init`]: InlineViewport::init
    hyperlinks: bool,
    /// The terminal's graphics capability and the pictures encoded for it
    /// (`docs/rendering/images.md`). Built once in [`init`] — from the environment and
    /// `TIOCGWINSZ`, and where those name nothing, from the terminal's own
    /// answer inside the cursor query's read, never a stdin reader of its
    /// own (invariant 1; `images::Detection` explains what that would cost).
    /// Every paint path stamps the reserved blocks through it just before the
    /// cells go out, which is the [`visible_cells`] rule: a path that skips
    /// the stamp shows blank rows in that view alone.
    ///
    /// [`init`]: InlineViewport::init
    images: ImageStore,
    /// The name the terminal gave for itself when [`init`]'s startup read
    /// asked it (`XTVERSION`, `term::query`): `WezTerm 20240203-…`,
    /// `kitty(0.36.4)`. The read asks for the pictures' sake where the
    /// environment names no graphics protocol, and for the links' where it
    /// leaves open whether a label can stand alone
    /// ([`links::wants_terminal_name`]). `None` when it asked neither — a
    /// multiplexer or a console is in between, or the environment settled
    /// both — or the terminal gave no name. It is the one statement about
    /// the terminal that is the terminal's own, which is what lets a link
    /// hide its address over `ssh` ([`links::detect_target_display`],
    /// `docs/rendering/links.md`).
    ///
    /// [`init`]: InlineViewport::init
    terminal_name: Option<String>,
    /// What [`init`]'s startup read took in that was not the terminal's
    /// answer: keys typed while it waited (`term::query`). The loop takes
    /// them once, through [`take_typeahead`], and replays them before its
    /// first `select!` — so nothing typed while the app was starting is lost
    /// to the read that had to come first.
    ///
    /// [`init`]: InlineViewport::init
    /// [`take_typeahead`]: InlineViewport::take_typeahead
    typeahead: Vec<u8>,
    /// A viewport with no terminal behind it — a headless run's
    /// ([`headless`](InlineViewport::headless), `docs/cli/headless.md`): every
    /// method that would paint returns at once and every commit is dropped
    /// as it is queued, so the session runs whole and shows nothing.
    headless: bool,
    /// The block of committed rows that may still be repainted in place —
    /// the startup banner while the conversation under it is empty
    /// ([`anchor_above`], `docs/screen/mascot-animation.md`). `None` nearly always:
    /// once a conversation starts, once any of the block has scrolled off
    /// the top, and after a dimension change or purge rebuild until the loop
    /// declares the rebuilt banner again.
    ///
    /// [`anchor_above`]: InlineViewport::anchor_above
    anchor: Option<anchor::Anchor>,
    /// Whether this terminal keeps the rows that scroll off inside margins
    /// ([`margins_keep_scrollback`]) — what a frame needs to move the
    /// conversation without moving the box ([`moves`],
    /// `docs/architecture/flicker.md` *The box is never rewritten*). Off,
    /// every scroll is the whole screen's.
    margins: bool,
    /// Whether a picture may stand on the screen that is not made of cells:
    /// a sixel or iTerm2 one, drawn over them. Terminals disagree on whether
    /// those move with the rows inside margins, so while one may be up the
    /// whole screen scrolls. Cleared with the screen, on a purge rebuild.
    pictured: bool,
    /// What the terminal's scrollback is still owed, once a rebuild has
    /// painted the screen before the rows above it ([`reflow_screen`],
    /// `docs/architecture/scrollback-refill.md`). `None` nearly always. Rows
    /// enter a scrollback in order, so while it stands no frame lets one off
    /// the top of the screen: the frame deletes it ([`shift_rows`]) and it is
    /// kept here.
    ///
    /// [`reflow_screen`]: InlineViewport::reflow_screen
    /// [`shift_rows`]: InlineViewport::shift_rows
    backlog: Option<Backlog>,
}

/// How many rows at the top of the screen what the scrollback is owed is
/// written through ([`InlineViewport::refill_scrollback`]): as few as margins
/// can hold, since they have to be put back after every slice.
const OWED_ROWS: u16 = 2;

/// About how many bytes of what is owed go out in one write on the way out
/// ([`InlineViewport::restore`]), when nothing is left to wait behind them.
const LAST_SLICE_BYTES: usize = 64 * 1024;

/// The size a headless viewport pretends to have — what the session's
/// renderers wrap to for rows nobody sees.
const HEADLESS_SIZE: (u16, u16) = (100, 50);

/// The most cells one slice of a commit is rendered into
/// ([`InlineViewport::draw_rendered`]). A ratatui cell is about 40 bytes, so
/// a slice stays near 80 KiB at any width — under glibc's default 128 KiB
/// mmap threshold, which a freed buffer larger than that would raise for the
/// rest of the session (`docs/performance/memory.md`).
const COMMIT_SLICE_CELLS: usize = 2_048;

/// The rows of a `width`-column screen one commit slice holds — at least one.
fn commit_slice_rows(width: u16) -> u16 {
    let rows = COMMIT_SLICE_CELLS / usize::from(width.max(1));
    u16::try_from(rows.max(1)).unwrap_or(u16::MAX)
}

/// The next slice of a commit's `rows`: `per_slice` of them, at most `left`
/// — and where that would end inside a picture block, the rest of the block
/// too, as far as `left` allows. Pictures are stamped per slice, and a sixel
/// piece is drawn in whole six-pixel bands: a block cut at a slice's edge
/// would lose a strip of the picture at the cut, in scrollback for good. So
/// a slice grows to hold a block whole, which the block's own size bounds.
fn next_slice(
    rows: &mut std::iter::Peekable<impl Iterator<Item = Line<'static>>>,
    left: usize,
    per_slice: usize,
) -> Vec<Line<'static>> {
    let mut slice: Vec<Line<'static>> = rows.by_ref().take(per_slice.min(left)).collect();
    while slice.len() < left
        && let Some((id, _)) = slice.last().and_then(block_row)
        && rows
            .peek()
            .and_then(block_row)
            .is_some_and(|(next, row)| next == id && row > 0)
    {
        slice.extend(rows.next());
    }
    slice
}

/// The picture block `line` is a row of — its `(placement id, row)` — when
/// it is one ([`images::carrier_parts`]).
fn block_row(line: &Line<'_>) -> Option<(u32, u16)> {
    std::iter::once(&line.style)
        .chain(line.spans.iter().map(|span| &span.style))
        .find_map(|style| style.underline_color.and_then(images::carrier_parts))
}

impl InlineViewport {
    /// Enter raw mode and reserve `min_height` rows at the bottom for the live
    /// region, anchored to the current cursor row (mirrors how ratatui seats an
    /// inline viewport). On Unix the cursor and optional graphics replies come
    /// from one synchronous startup read (`term::query`); on Windows the
    /// console API gives the cursor without reading input. Both precede the
    /// loop's `EventStream` (invariant 1; `docs/architecture/windows.md`).
    pub fn init(min_height: u16) -> io::Result<Self> {
        // Decide up front whether to turn on keyboard enhancement, so the panic
        // hook captures the same answer and only pops the stack if we pushed.
        // The Windows event source reads native input records, not kitty keys.
        let keyboard_enhanced = cfg!(unix)
            && !keyboard_enhancement_disabled(
                std::env::var(DISABLE_KEYBOARD_ENHANCEMENT_ENV)
                    .ok()
                    .as_deref(),
            );
        install_panic_hook(keyboard_enhanced);
        enable_raw_mode()?;
        // Every fallible step from here on runs with raw mode ON, and the
        // caller has no viewport to `restore()` when init itself fails — a
        // bare `?` would strand the parent shell in raw mode (the concrete
        // case: the DSR cursor query timing out). Unwind the terminal state
        // (the panic hook's teardown, minus the alt screen) before
        // propagating the error.
        Self::init_in_raw_mode(min_height, keyboard_enhanced).inspect_err(|_| {
            if keyboard_enhanced {
                let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
            }
            #[cfg(unix)]
            let _ = execute!(io::stdout(), DisableFocusChange, DisableBracketedPaste);
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), Show);
        })
    }

    /// The raw-mode half of [`init`] — split out so a failure in any step can
    /// unwind the modes already set instead of propagating with raw mode on.
    ///
    /// [`init`]: InlineViewport::init
    fn init_in_raw_mode(min_height: u16, keyboard_enhanced: bool) -> io::Result<Self> {
        let mut backend = CrosstermBackend::new(Output::terminal()?);
        // What graphics the environment says this terminal speaks, decided
        // *before* the cursor query so that one read can carry the question
        // the environment could not answer: where it leaves the half-block
        // fallback, the kitty graphics query and `XTVERSION` ride ahead of
        // the cursor query, and the terminal's answers come back in order
        // (`term::query`, `docs/rendering/images.md`). `ratatui_image`'s own stdio
        // probe is no option — it leaks a reader thread that eats keystrokes
        // on a terminal that never answers (invariant 1, `images::Detection`).
        let detection =
            (!images::images_disabled(std::env::var(images::IMAGES_ENV).ok().as_deref()))
                .then(images::Detection::from_env);
        // The terminal's name is asked on the links' own account too, where
        // the environment leaves open whether a link's label can stand
        // alone (`links::wants_terminal_name`, `docs/rendering/links.md` *The
        // terminal's own answer*) — over `ssh` from iTerm2, say, where the
        // picture detection has named iTerm2's protocol and asks nothing.
        #[cfg(unix)]
        let replies = startup_read(
            detection
                .as_ref()
                .is_some_and(images::Detection::wants_query),
            links::wants_terminal_name(|name| std::env::var(name).ok()),
        )?;
        #[cfg(windows)]
        let replies = query::StartupReplies {
            cursor: backend.get_cursor_position()?,
            graphics: images::GraphicsReply::default(),
            typed: Vec::new(),
        };
        // Read once the terminal has answered, not before the question:
        // `docker run -it` and a tiling window manager size a terminal moments
        // after the program in it starts, and nothing hears a SIGWINCH yet
        // (`unheard_resize`, `scripts/smoke.sh` Phase 210).
        let size = backend.size()?;
        let screen = Rect::new(0, 0, size.width, size.height);
        let height = min_height.clamp(1, size.height.max(1));
        // A screen that shrank since the answer kept its cursor on it.
        let cursor_row = replies.cursor.y.min(size.height.saturating_sub(1));
        // Turn on bracketed paste so a real paste arrives as one `Event::Paste`
        // (a large one collapses to a `[Pasted Content N chars]` placeholder —
        // see docs/input/paste.md) instead of a burst of synthetic key presses. Like
        // the keyboard-enhancement push below, this is a terminal mode-set with
        // no reply, so it adds no stdin reader (invariant 1 holds). The Windows
        // event source does not parse paste brackets.
        #[cfg(unix)]
        let _ = execute!(backend, EnableBracketedPaste);
        // …and focus reporting, so the app hears the user step away and come
        // back (docs/slash-commands/recap.md): a mode-set with no reply too —
        // tmux answers it with where the focus is now, which arrives as an
        // ordinary event. A terminal without it ignores the sequence, and the
        // Windows console reports focus unasked.
        #[cfg(unix)]
        let _ = execute!(backend, EnableFocusChange);
        // Push the kitty keyboard-enhancement flags *after* the cursor query (a
        // push gets no reply, so it adds no stdin reader — invariant 1 holds) and
        // before the EventStream exists. DISAMBIGUATE_ESCAPE_CODES is what makes a
        // terminal report Shift+Enter as a modified Enter instead of a bare `\r`;
        // terminals that don't support it ignore the sequence. We deliberately do
        // *not* call crossterm's `supports_keyboard_enhancement()` probe — it
        // blocks up to 2s on terminals that never answer. See docs/input/shift-enter.md.
        if keyboard_enhanced {
            let _ = execute!(
                backend,
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            );
        }
        // Make room below the cursor for the viewport, scrolling if we're near
        // the bottom, and anchor the viewport top to where the cursor ended up.
        let below = height.saturating_sub(1);
        backend.append_lines(below)?;
        let available = size.height.saturating_sub(cursor_row).saturating_sub(1);
        let scrolled = below.saturating_sub(available);
        let top = cursor_row.saturating_sub(scrolled);

        let view = Rect::new(0, top, size.width, height);
        // Anything still undetected degrades to unicode half-blocks, which are
        // ordinary cells and need no protocol at all.
        let images = detection.map_or_else(ImageStore::disabled, |detection| {
            detection.into_store(&replies.graphics)
        });
        backend.hide_cursor()?;
        Ok(Self {
            backend,
            screen,
            view,
            prev: None,
            overlay_prev: None,
            pending_switch: None,
            pending: Vec::new(),
            modal_scrolled: false,
            painted_bottom: top.saturating_add(height),
            seat: None,
            keyboard_enhanced,
            hyperlinks: !links::hyperlinks_disabled(
                std::env::var(links::HYPERLINKS_ENV).ok().as_deref(),
            ),
            images,
            terminal_name: replies.graphics.version,
            typeahead: replies.typed,
            headless: false,
            anchor: None,
            margins: margins_keep_scrollback(|name| std::env::var(name).ok()),
            pictured: false,
            backlog: None,
        })
    }

    /// A viewport with no terminal at all, for a headless run
    /// (`docs/cli/headless.md`): no raw mode, no cursor query, no reader — the
    /// session it serves runs whole, and nothing it would paint is painted.
    /// Every commit is dropped as it is queued ([`insert_before`]), and
    /// every method that writes returns at once.
    ///
    /// [`insert_before`]: InlineViewport::insert_before
    #[must_use]
    pub fn headless() -> Self {
        let (width, height) = HEADLESS_SIZE;
        let screen = Rect::new(0, 0, width, height);
        Self {
            backend: CrosstermBackend::new(Output::Nowhere),
            screen,
            view: Rect::new(0, 0, width, 1),
            prev: None,
            overlay_prev: None,
            pending_switch: None,
            pending: Vec::new(),
            modal_scrolled: false,
            painted_bottom: 1,
            seat: None,
            keyboard_enhanced: false,
            hyperlinks: false,
            images: ImageStore::disabled(),
            terminal_name: None,
            typeahead: Vec::new(),
            headless: true,
            anchor: None,
            margins: true,
            pictured: false,
            backlog: None,
        }
    }

    /// A viewport over a `width` × `height` screen that is painted exactly as
    /// a terminal's is — every paint path runs and renders the same cells —
    /// with the bytes dropped instead of sent. What a paint costs is measured
    /// on it (`tests/commit_memory.rs`, `docs/performance/memory.md`); a session runs on
    /// [`init`] or [`headless`].
    ///
    /// [`init`]: InlineViewport::init
    /// [`headless`]: InlineViewport::headless
    #[must_use]
    pub fn offscreen(width: u16, height: u16) -> Self {
        Self {
            screen: Rect::new(0, 0, width, height),
            view: Rect::new(0, 0, width, 1),
            headless: false,
            ..Self::headless()
        }
    }

    /// Whether this viewport has no terminal behind it
    /// ([`headless`](Self::headless)).
    #[must_use]
    pub const fn is_headless(&self) -> bool {
        self.headless
    }

    /// Write `escape` to the terminal as it is, and send it at once: a
    /// sequence that changes nothing on screen (herdr-core's status,
    /// `docs/cli/herdr.md`). The loop calls it between frames, where every
    /// paint has flushed, so it can never land inside one. Nothing is
    /// written on a [`headless`](Self::headless) viewport.
    pub fn write_escape(&mut self, escape: &str) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        self.backend.write_all(escape.as_bytes())?;
        Write::flush(&mut self.backend)
    }

    /// The name the terminal answered the startup read with, when the read
    /// asked and it gave one — see the field. Always `None` on a headless
    /// viewport, which has no terminal to ask.
    #[must_use]
    pub fn terminal_name(&self) -> Option<&str> {
        self.terminal_name.as_deref()
    }

    /// The keys typed while [`init`]'s startup read waited on the terminal,
    /// as the events the loop's `EventStream` would have read for them
    /// (`term::query::typed_events`) — handed over once. The read stops on
    /// the cursor report, so these come before anything the stream reads.
    ///
    /// [`init`]: InlineViewport::init
    pub fn take_typeahead(&mut self) -> Vec<Event> {
        query::typed_events(&std::mem::take(&mut self.typeahead))
    }

    /// What this terminal can do about pictures: whether one can be drawn at
    /// all, its cell size in pixels, and the protocol's name — the three
    /// facts the loop pushes into [`crate::images::set_policy`] at bootstrap
    /// (the `set_clock` pattern). See `docs/rendering/images.md`.
    #[must_use]
    pub fn image_capability(&self) -> (bool, Option<images::FontSize>, Option<&'static str>) {
        (
            self.images.is_available(),
            self.images.font_size(),
            self.images.protocol_name(),
        )
    }

    /// Drop every encoded picture, so the next paint re-encodes from the file.
    /// The loop calls this when `/settings` changes the image geometry; the
    /// scrollback purge (`clear_scrollback_and_screen`) does it for itself.
    pub fn invalidate_images(&mut self) {
        self.images.invalidate();
    }

    /// The full terminal area, `(0, 0, width, height)` — not the live region,
    /// which is the private `view` field.
    #[must_use]
    pub const fn screen(&self) -> Rect {
        self.screen
    }

    /// The live region's top row — equivalently, how many screen rows above it
    /// hold committed conversation (the region always sits directly below the
    /// last committed row).
    #[must_use]
    pub const fn view_top(&self) -> u16 {
        self.view.y
    }

    /// The screen row just below the last **painted** live region (its bottom,
    /// exclusive) — where the region actually ended on screen, as opposed to
    /// the *tracked* `view` rect, whose height [`set_view_height`] re-syncs
    /// between paints to plan the next flush. With [`view_top`] and
    /// [`pending_rows`], what the loop's draw tick feeds
    /// [`ui::modal_needs_rebuild`] to catch a modal region about to seat
    /// short of the screen bottom it was painted flush against
    /// (`docs/tools/permissions.md`).
    ///
    /// [`set_view_height`]: InlineViewport::set_view_height
    /// [`view_top`]: InlineViewport::view_top
    /// [`pending_rows`]: InlineViewport::pending_rows
    #[must_use]
    pub const fn painted_bottom(&self) -> u16 {
        self.painted_bottom
    }

    /// Rows queued by [`insert_before`] and not yet flushed — the lines the
    /// next frame's flush will seat the live region below.
    ///
    /// [`insert_before`]: InlineViewport::insert_before
    #[must_use]
    pub const fn pending_rows(&self) -> usize {
        self.pending.len()
    }

    /// Declare the last `rest.len()` rows committed above the live region —
    /// the banner and its spacer, queued a moment ago or just written by a
    /// rebuild — as the block this viewport may repaint in place
    /// (`docs/screen/mascot-animation.md`). From here [`pose_anchor`] says what the
    /// block should show and every [`draw`] writes the cells that differ,
    /// until the loop [`release_anchor`]s it, any of it scrolls off the top,
    /// or a resize or [`reflow`] moves the screen (each of which drops the
    /// declaration: the rebuilt banner is declared anew).
    ///
    /// `rest` is what was committed, and what the block is put back to
    /// before its rows may move — only the banner standing still ever
    /// reaches scrollback.
    ///
    /// [`pose_anchor`]: InlineViewport::pose_anchor
    /// [`release_anchor`]: InlineViewport::release_anchor
    /// [`draw`]: InlineViewport::draw
    /// [`reflow`]: InlineViewport::reflow
    pub fn anchor_above(&mut self, rest: Vec<Line<'static>>) {
        if self.headless || rest.is_empty() {
            return;
        }
        self.anchor = Some(anchor::Anchor::new(rest, self.pending.len()));
    }

    /// Whether a block is anchored above the live region — after a draw,
    /// whether the banner is still on screen where it can be repainted,
    /// which is the loop's cue to keep scheduling its frames.
    #[must_use]
    pub const fn has_anchor(&self) -> bool {
        self.anchor.is_some()
    }

    /// Say what the anchored block should show from the next [`draw`] on:
    /// its rows in the mascot's current pose. A no-op with no block, and a
    /// frame whose pose is what the screen already shows writes nothing.
    ///
    /// [`draw`]: InlineViewport::draw
    pub fn pose_anchor(&mut self, lines: Vec<Line<'static>>) {
        if let Some(anchor) = &mut self.anchor {
            anchor.pose(lines);
        }
    }

    /// Ask that the anchored block stand as it was committed from the next
    /// [`draw`] on — what a frame says of a banner whose mascot is not to
    /// move. It costs nothing while the block stands there already.
    ///
    /// [`draw`]: InlineViewport::draw
    pub fn still_anchor(&mut self) {
        if let Some(anchor) = &mut self.anchor {
            anchor.stand_still();
        }
    }

    /// Let the anchored block go: the next [`draw`] puts it back to the rows
    /// it was committed as and forgets it. The loop calls this the moment
    /// the conversation stops being empty — from there the banner is
    /// history, and history does not move.
    ///
    /// [`draw`]: InlineViewport::draw
    pub const fn release_anchor(&mut self) {
        if let Some(anchor) = &mut self.anchor {
            anchor.release();
        }
    }

    /// Whether the screen moved one-way while an inline modal was open (see
    /// `modal_scrolled`) — the prompt's plain collapse cannot restore what
    /// moved, so its close must purge-rebuild. The loop's draw tick reads
    /// this to route the close; [`take_modal_scrolled`] is the consuming
    /// read.
    ///
    /// [`take_modal_scrolled`]: InlineViewport::take_modal_scrolled
    pub const fn modal_scrolled(&self) -> bool {
        self.modal_scrolled
    }

    /// Take the moved-under-a-modal note (see `modal_scrolled`), clearing it.
    /// Called by the close's purge rebuild, which regenerates everything the
    /// note stood for.
    pub const fn take_modal_scrolled(&mut self) -> bool {
        std::mem::replace(&mut self.modal_scrolled, false)
    }

    /// Repaint the live region at the new `height`, keeping it **content-anchored**
    /// (its top fixed — it grows downward, not up from the bottom), and place the
    /// hardware cursor on the input's prompt row (derived via
    /// [`ui::cursor_position`], which accounts for the streaming strip, the
    /// queue, the band and the footer). The composer keeps its cursor even while
    /// a reply streams — codex-style, typing mid-turn stays focused; the cursor
    /// is hidden only on the Ctrl+O alternate screen ([`enter_overlay`]).
    ///
    /// Any lines queued by [`insert_before`] are written above the viewport
    /// first, **inside the same frame** — scrollback growth and the box repaint
    /// land as one atomic update (codex's pending-history pattern; the streaming
    /// flicker fix, `docs/architecture/flicker.md`).
    ///
    /// The box grows in place until it reaches the screen bottom, at which point
    /// it scrolls the chat up into scrollback; a shrink blanks the rows it vacates.
    /// A tool-permission prompt ([`ui::region_is_modal`]) grows the same way —
    /// its scroll keeps the conversation reachable in real scrollback while it
    /// asks — but the one-way move is noted (`modal_scrolled`) so the prompt's
    /// close can purge-rebuild instead of shrinking over the rows it can't
    /// refill (`docs/tools/permissions.md`).
    ///
    /// A frame the screen already shows — no line to commit, the region where
    /// it was, every cell the same, the cursor on the same seat — is
    /// **silence on the wire**, as an unchanged [`draw_overlay`] frame is: not
    /// a cell, not even the synchronized update or the cursor's hide and
    /// move (`docs/performance/idle-cpu.md`).
    ///
    /// [`enter_overlay`]: InlineViewport::enter_overlay
    /// [`insert_before`]: InlineViewport::insert_before
    /// [`draw_overlay`]: InlineViewport::draw_overlay
    pub fn draw(
        &mut self,
        height: u16,
        render: impl FnOnce(Rect, &mut Buffer),
        app: &App,
    ) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        let height = height.clamp(1, self.screen.height.max(1));
        // With no commit to flush, nothing moves the region before it is
        // painted, so it is rendered before a byte is queued — and a frame
        // the screen already shows is not written at all. Most frames booked
        // while agents stream a reply in the background are such frames: a
        // token count that still rounds to the same `4.4k` changes no cell.
        let frame = if self.pending.is_empty() {
            let repin = ui::repin(self.view.y, self.view.height, height, self.screen.height);
            let area = Rect::new(0, repin.top, self.screen.width, height);
            let buf = self.render_region(area, render);
            if self.already_shows(&buf, &repin, app) {
                // What the paint would have left, minus the writing: the
                // region's place, and a block let go (or carried off the
                // top) forgotten. Its pose is not due, so nothing is written.
                self.view = area;
                return self.paint_anchor();
            }
            LiveFrame::Rendered(buf)
        } else {
            LiveFrame::Pending(render)
        };
        // Emit the whole frame inside a synchronized update (BSU/ESU, DEC mode 2026):
        // the terminal buffers everything between the markers and swaps it in one
        // atomic step, so neither a fast burst of keystrokes nor a scrollback commit
        // ever shows a half-painted frame, a missing box, or the cursor mid-flight.
        // This is the trick codex wraps its draws in. Terminals lacking 2026 ignore
        // the markers. `EndSynchronizedUpdate` is always *queued* (before the
        // `painted?` short-circuit below) so a clean frame closes the update; if a
        // write fails mid-frame the ESU may go unflushed with the cursor still
        // hidden, but that error unwinds the loop and `restore()` flushes + shows
        // the cursor microseconds later, so the terminal is never left that way.
        self.begin_frame()?;
        // Hide the hardware cursor for the duration of the frame, before any
        // scroll (`flush_pending`'s `write_above`) or cell blit moves it — the
        // frame's closing `paint_frame` re-seats it on the prompt row and shows
        // it again. codex's rule: the cursor is only ever *shown* at its final
        // resting position, never left visible while the screen is repainted. On
        // terminals with a cursor-trail animation (kitty) a still-shown cursor
        // otherwise streaks across the screen as the redraw drags it around
        // (worst on a scrollback commit, which yanks it up then back). Hiding is
        // free on plain terminals — it lands in the same synchronized update, so
        // the cursor simply reappears at the prompt with no visible flicker.
        queue!(self.backend, Hide)?;
        let painted = self.paint_live(height, frame, app);
        let ended = queue!(self.backend, EndSynchronizedUpdate);
        self.prev = Some(painted?);
        ended?;
        self.flush_frame()
    }

    /// Whether the screen already shows `buf`, the frame [`draw`] rendered at
    /// `repin` with no line to flush: the region neither scrolls nor leaves a
    /// row to blank, every cell is the last frame's, the anchored block has
    /// no pose to paint, and the cursor already sits — shown or hidden — on
    /// the seat this frame would give it. Painting such a frame writes
    /// nothing a terminal could show. A screen switch waiting for the frame
    /// ([`exit_overlay`]) has dropped `prev`, so it is always written.
    ///
    /// [`draw`]: InlineViewport::draw
    /// [`exit_overlay`]: InlineViewport::exit_overlay
    fn already_shows(&self, buf: &Buffer, repin: &ui::Repin, app: &App) -> bool {
        let area = buf.area;
        repin.scroll_up == 0
            && repin.clear_below == 0
            && self.painted_bottom == area.bottom()
            && self.prev.as_ref() == Some(buf)
            && !self
                .anchor
                .as_ref()
                .is_some_and(|anchor| anchor.paints(area.y))
            && self.seat == Some(Self::seat_for(area, app))
    }

    /// Render the live region into a buffer of its own at `area`, pictures
    /// stamped in — what every inline paint writes from.
    fn render_region(&mut self, area: Rect, render: impl FnOnce(Rect, &mut Buffer)) -> Buffer {
        let mut buf = Buffer::empty(area);
        render(area, &mut buf);
        self.stamp_pictures(&mut buf);
        buf
    }

    /// Stamp the reserved pictures into rows about to be painted on the
    /// conversation's screen, noting one that is drawn over the cells rather
    /// than in them (`pictured`).
    fn stamp_pictures(&mut self, buf: &mut Buffer) {
        self.images.stamp(buf);
        self.pictured |= self.images.draws_over_cells()
            && buf
                .content
                .iter()
                .any(|cell| matches!(cell.diff_option, CellDiffOption::ForcedWidth(_)));
    }

    /// The moves that make room for this frame ([`moves`]), where the
    /// terminal can make them and the screen still shows what was last
    /// painted on it. `None` for a frame whose region stays where it is, and
    /// for one that has to scroll the whole screen and paint the region over
    /// it: the first, the return from an overlay, one with a picture drawn
    /// over the cells, and every one in a terminal that would lose what
    /// scrolls off inside margins.
    fn plan_moves<R>(&self, height: u16, frame: &LiveFrame<R>) -> Option<Moves> {
        let shown = self.prev.as_ref()?;
        if !self.margins || self.pictured {
            return None;
        }
        // A commit that brings such a picture may take several scrolls to
        // write, the later ones with the picture already up.
        if self.images.draws_over_cells()
            && self.pending.iter().any(|line| block_row(line).is_some())
        {
            return None;
        }
        let head = match frame {
            LiveFrame::Rendered(buf) if buf.area == shown.area => return None,
            LiveFrame::Rendered(buf) => moves::parting(shown, buf),
            LiveFrame::Pending(_) => 0,
        };
        let commits = self.pending.len();
        let moves = Moves::plan(shown.area, head, commits, height, self.screen.height)?;
        // While rows may not enter the scrollback the screen's first one
        // stays where it is ([`shift_rows`](Self::shift_rows)), so it can't
        // be one of the region's that moves, nor one closed up.
        let first_stays = moves.area.y > 0 && moves.seam > 0;
        (self.backlog.is_none() || first_stays).then_some(moves)
    }

    /// The body of a frame whose rows the terminal shifts itself: make the
    /// `moves`, write the commit into the rows that opened above the region,
    /// and paint the cells of the region that changed — of the box, as a
    /// rule, none (`docs/architecture/flicker.md` *The box is never
    /// rewritten*). Returns the painted buffer for `prev`.
    fn paint_moved<R: FnOnce(Rect, &mut Buffer)>(
        &mut self,
        moves: &Moves,
        frame: LiveFrame<R>,
        app: &App,
    ) -> io::Result<Buffer> {
        let commits = u16::try_from(self.pending.len()).unwrap_or(u16::MAX);
        if commits > 0 || moves.scrolls(commits) {
            // The two notes the whole-screen path makes, for the same
            // reasons ([`paint_live`](Self::paint_live)): only the banner
            // standing still may scroll away, and a prompt that pushed the
            // chat up can't give the rows back when it closes.
            self.settle_anchor()?;
            self.modal_scrolled |= ui::region_is_modal(app);
        }
        if moves.opened > 0 && moves.seam < self.painted_bottom {
            self.queue_cursor(0, moves.seam)?;
            write!(self.backend, "\x1b[{}L", moves.opened)?;
        }
        if moves.closed > 0 {
            self.queue_cursor(0, moves.seam)?;
            write!(self.backend, "\x1b[{}M", moves.closed)?;
        }
        self.write_pending(moves.seam, moves.floor, moves.fresh)?;
        // The region's rows as the moves left them: what the paint below is
        // a diff against.
        self.prev = self.prev.take().map(|shown| moves.carry(shown));
        self.view = moves.area;
        self.painted_bottom = moves.area.bottom();
        let buf = match frame {
            LiveFrame::Rendered(buf) => {
                debug_assert_eq!(buf.area, self.view, "rendered where it is painted");
                buf
            }
            LiveFrame::Pending(render) => self.render_region(self.view, render),
        };
        let still = ui::Repin {
            scroll_up: 0,
            top: self.view.y,
            clear_below: 0,
        };
        self.paint_frame(&buf, &still, self.view.height, app)?;
        Ok(buf)
    }

    /// The body of one inline frame, bracketed by [`draw`]'s synchronized update:
    /// flush the pending scrollback lines, re-pin the viewport to `height`,
    /// render and paint the live region. Returns the painted buffer for `prev`.
    ///
    /// [`draw`]: InlineViewport::draw
    fn paint_live<R: FnOnce(Rect, &mut Buffer)>(
        &mut self,
        height: u16,
        frame: LiveFrame<R>,
        app: &App,
    ) -> io::Result<Buffer> {
        if let Some(moves) = self.plan_moves(height, &frame) {
            return self.paint_moved(&moves, frame, app);
        }
        // The pending flush reserves `self.view.height` rows *below* the lines
        // it writes ([`write_above_chunk`]'s scroll plan) — sync the tracked
        // height to THIS frame's height first. A commit that lands in the same
        // frame as a strip collapse — a forming table's whole block committing
        // at its close, shrinking the multi-row preview to one row
        // (docs/rendering/table-streaming.md) — would otherwise reserve the stale taller
        // strip, land the viewport that much higher, and leave the vacated
        // rows as a blank band under the box (invariant 3; the reported bug —
        // the turn-end `set_view_height` reseat only covers the turn-end
        // flush, not a mid-stream collapse). Gated on pending lines: without a
        // flush the height change must flow through `ui::repin` below, whose
        // shrink is what blanks the rows an in-place shrink vacates.
        let flushing = !self.pending.is_empty();
        if flushing {
            self.view.height = height;
        }
        self.flush_pending()?;
        let repin = ui::repin(self.view.y, self.view.height, height, self.screen.height);
        // The region is about to push the screen up: the anchored block goes
        // back to its rest rows first, at the row it still sits on — only
        // the banner standing still may scroll away
        // (`docs/screen/mascot-animation.md`). The frame's closing paint re-poses
        // it where it lands, if it is still on screen.
        if repin.scroll_up > 0 {
            self.settle_anchor()?;
        }
        // A tool-permission prompt grows by this same rule — the chat above
        // it scrolls into the terminal's **real** scrollback, so the user can
        // scroll up and read while it asks (`docs/tools/permissions.md`; the
        // covering geometry this replaces held those rows in no buffer at
        // all, which read as "terminal scroll is disabled" — worst in kitty).
        // But the move is one-way: the collapse back to the composer cannot
        // refill what a grow scrolled off (or what a commit under the open
        // prompt scrolled — a batch's cell resolving between back-to-back
        // prompts), so note it and the loop answers the prompt's close with a
        // purge rebuild instead of the plain shrink that stranded the box
        // over a blank band.
        if ui::region_is_modal(app) && (flushing || repin.scroll_up > 0) {
            self.modal_scrolled = true;
        }
        self.view = Rect::new(0, repin.top, self.screen.width, height);
        let buf = match frame {
            // Rendered by `draw` at this very place: with no line to flush,
            // nothing has moved the region since.
            LiveFrame::Rendered(buf) => {
                debug_assert_eq!(buf.area, self.view, "rendered where it is painted");
                buf
            }
            LiveFrame::Pending(render) => self.render_region(self.view, render),
        };
        self.paint_frame(&buf, &repin, height, app)?;
        Ok(buf)
    }

    /// Paint one already-rendered frame `buf` to the backend: scroll as `repin`
    /// says, emit the cells **over whatever the rows hold**, blank the rows the
    /// previous region left below the new one, and place the cursor. Split out
    /// so [`draw`] can bracket exactly this work in a synchronized update. When
    /// the region sat still (no scroll, no vacated rows, same rect as last
    /// frame) only the cells that **changed** since `prev` are sent — a
    /// keystroke ships a couple of cells, not the whole region; otherwise it
    /// repaints in full.
    ///
    /// The order is the point: the box is painted in place and **never
    /// blanked first**. A scrollback commit used to clear the whole region
    /// (`ESC[J`) before this repaint, which put one presentable boxless state
    /// inside every commit frame — invisible under a synchronized update,
    /// but a terminal without mode 2026 that renders a half-parsed frame (a
    /// commit frame is a few KB, a pty read is 4 KB) showed the box vanish and
    /// return once per committed line, which a slow model makes a blink a
    /// second. Overwriting instead leaves such a terminal a partly-updated box
    /// at worst (`docs/architecture/slow-stream.md`). What a frame *does* blank is exactly
    /// the rows the last painted region occupied below this one — a shrink's
    /// vacated rows (`repin.clear_below`), or the tail of a region a commit
    /// pushed down by fewer rows than the strip collapsed (`painted_bottom`,
    /// carried through the scrolls) — and those sit below the box, which is
    /// the bottom-most content, so blanking them can never blink anything.
    ///
    /// [`draw`]: InlineViewport::draw
    fn paint_frame(
        &mut self,
        buf: &Buffer,
        repin: &ui::Repin,
        height: u16,
        app: &App,
    ) -> io::Result<()> {
        self.scroll_up(repin.scroll_up)?;
        let bottom = repin.top.saturating_add(height);
        match &self.prev {
            Some(prev)
                if repin.scroll_up == 0 && repin.clear_below == 0 && prev.area == buf.area =>
            {
                let updates = changed_cells(prev, buf);
                if !updates.is_empty() {
                    self.draw_cells(updates.into_iter())?;
                }
            }
            _ => self.blit(buf)?,
        }
        // Below the region is always free, so taking the larger of the two
        // stale bottoms over-clears at worst a blank row.
        let stale_bottom = self
            .painted_bottom
            .max(bottom.saturating_add(repin.clear_below));
        if stale_bottom > bottom {
            self.clear_rows(bottom, stale_bottom - bottom)?;
        }
        // Record where this frame's region actually ended on screen — the
        // datum `painted_bottom` serves the loop (`view.height` alone can't:
        // `set_view_height` re-syncs it between paints for the flush plan)
        // and the next frame's stale-row clear above.
        self.painted_bottom = bottom;
        // The anchored block's pose, in place above the region — after every
        // scroll of the frame and before the cursor is seated, so it lands
        // in the same synchronized update and the cursor never rests there.
        self.paint_anchor()?;
        self.keep_page()?;
        self.seat_cursor(app)
    }

    /// Close a frame's painting: put the hardware cursor on its seat in the
    /// live region and show it again.
    fn seat_cursor(&mut self, app: &App) -> io::Result<()> {
        let (x, y, shown) = Self::seat_for(self.view, app);
        // Unknown until both escapes are queued: a frame that failed
        // part-way left the cursor on no seat a later frame may trust.
        self.seat = None;
        self.queue_cursor(x, y)?;
        // Re-show the cursor at its final prompt seat, undoing the frame-start
        // Hide ([`draw`]/[`reflow`]) now that every scroll and blit that would
        // have dragged it around is done — so it appears only here, never
        // mid-flight. Queue the Show, as the move above is queued (ratatui's
        // `show_cursor` and `set_cursor_position` would `execute!` — an extra
        // flush mid-synchronized-update); the frame goes out in one write.
        //
        // Unless the frame shows none at all ([`ui::cursor_visible`] — a
        // permission prompt's option list is a menu, not a text field): then
        // the frame-start Hide simply stands, and the cursor stays away for as
        // long as the options do. It is still *seated* above, so its return
        // when the prompt closes starts from a sensible row.
        if shown {
            queue!(self.backend, Show)?;
        }
        self.seat = Some((x, y, shown));
        Ok(())
    }

    /// The cursor's seat in a frame of the live region at `area` — its cell,
    /// and whether the frame shows it there ([`ui::cursor_visible`]).
    fn seat_for(area: Rect, app: &App) -> (u16, u16, bool) {
        let (x, y) = ui::cursor_position(area, app);
        (x, y, ui::cursor_visible(app))
    }

    /// A frame of the anchored block **alone**: repaint it in the pose the
    /// loop asked for and touch nothing else (`docs/screen/mascot-animation.md`
    /// *A frame of its own*). For the frames only the banner's mascot asked
    /// for, where nothing else on screen can have changed: a [`draw`] would
    /// render the whole live region into a buffer of its own to find that
    /// out, and that buffer is the largest thing an idle screen allocates
    /// (`docs/performance/memory.md`).
    ///
    /// The cells go out as they do inside a [`draw`] — one synchronized
    /// update, the cursor hidden while they are written and back on its
    /// seat after — and a frame with no cell to write is **silence on the
    /// wire**, not even a cursor move. Rows still queued for a flush wait
    /// for the [`draw`] that writes them, and nothing is written while the
    /// alternate screen is up.
    ///
    /// [`draw`]: InlineViewport::draw
    pub fn draw_anchor(&mut self, app: &App) -> io::Result<()> {
        if self.headless || !self.pending.is_empty() || OVERLAY_ACTIVE.load(Ordering::SeqCst) {
            return Ok(());
        }
        let paints = self
            .anchor
            .as_ref()
            .is_some_and(|anchor| anchor.paints(self.view.y));
        if !paints {
            // Nothing to write — but a block let go, or carried off the top,
            // is still forgotten here.
            return self.paint_anchor();
        }
        queue!(self.backend, BeginSynchronizedUpdate)?;
        queue!(self.backend, Hide)?;
        let painted = self.paint_anchor().and_then(|()| self.seat_cursor(app));
        let ended = queue!(self.backend, EndSynchronizedUpdate);
        painted?;
        ended?;
        Backend::flush(&mut self.backend)
    }

    /// Queue `lines` for scrollback directly above the viewport. No terminal
    /// I/O happens here (codex's `pending_history_lines`): the next [`draw`] or
    /// [`reflow`] writes them inside the same synchronized update as the
    /// live-region repaint, so the commit and the box land as one atomic frame
    /// (`docs/architecture/flicker.md`). Callers already schedule a frame after every state
    /// change; [`restore`] flushes any leftovers if the app quits first.
    ///
    /// [`draw`]: InlineViewport::draw
    /// [`reflow`]: InlineViewport::reflow
    /// [`restore`]: InlineViewport::restore
    pub fn insert_before(&mut self, lines: Vec<Line<'static>>) {
        if self.headless {
            return;
        }
        self.pending.extend(lines);
    }

    /// Write any queued [`insert_before`] lines above the viewport and empty the
    /// queue. Called inside a frame's synchronized update ([`draw`]) or, as a
    /// backstop, by [`restore`].
    ///
    /// [`insert_before`]: InlineViewport::insert_before
    /// [`draw`]: InlineViewport::draw
    /// [`restore`]: InlineViewport::restore
    fn flush_pending(&mut self) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        // The flush scrolls whatever does not fit: the anchored block goes
        // back to its rest rows before any of it can leave the screen
        // (`docs/screen/mascot-animation.md`).
        self.settle_anchor()?;
        let floor = Floor {
            margin: self.screen.height,
            reserve: self.view.height,
        };
        self.view.y = self.write_pending(self.view.y, floor, false)?;
        // The rows the region now occupies hold stale cells — the previous
        // region's lower rows, shifted up by the scroll — and they are
        // deliberately NOT blanked here: the live-region paint that follows
        // in this same frame overwrites every one of them in place, and
        // [`paint_frame`] blanks whatever the previous region left *below*
        // the new one. The `ESC[J` that used to sit here was a presentable
        // boxless state in every commit frame (it also needed ordering care
        // around a tmux bug that spilled a full clear followed by a scroll
        // into scrollback — moot with no full clear at all).
        // `docs/architecture/slow-stream.md`.
        //
        // [`paint_frame`]: InlineViewport::paint_frame
        self.prev = None; // the region's cells on screen are stale, not last-drawn
        Ok(())
    }

    /// Write the queued rows into the conversation from screen row `from`
    /// down ([`write_above`](Self::write_above)), telling the anchored block
    /// what went in under it. Returns the row under the last one.
    fn write_pending(&mut self, from: u16, floor: Floor, fresh: bool) -> io::Result<u16> {
        let lines = std::mem::take(&mut self.pending);
        let rows = lines.len();
        if let Some(backlog) = &mut self.backlog {
            backlog.commit(&lines);
        }
        let under = self.write_above(lines, from, floor, fresh)?;
        if let Some(anchor) = &mut self.anchor {
            anchor.flushed(rows);
        }
        Ok(under)
    }

    /// Repaint the anchored block's rows on screen with `lines` — the cells
    /// that differ from what they show, through the same emitter every other
    /// paint uses — and record it. Nothing is written for a block that is
    /// not (or no longer) wholly on screen, or that already shows `lines`.
    fn repaint_anchor(&mut self, lines: Vec<Line<'static>>) -> io::Result<()> {
        let Some(anchor) = &self.anchor else {
            return Ok(());
        };
        let Some(top) = anchor.top(self.view.y) else {
            return Ok(());
        };
        if self.screen.width == 0 || anchor.shown() == lines.as_slice() {
            return Ok(());
        }
        let cells = anchor::changed_cells(anchor.shown(), &lines, self.screen.width, top);
        self.draw_cells(cells.iter().map(|(x, y, cell)| (*x, *y, cell)))?;
        if let Some(anchor) = &mut self.anchor {
            anchor.painted(lines);
        }
        Ok(())
    }

    /// Put the anchored block back to the rows it was committed as, where it
    /// sits now — called before anything moves the screen (a flush, a
    /// growing region's scroll, the quit), so what scrolls into the
    /// terminal's scrollback is always the banner standing still.
    fn settle_anchor(&mut self) -> io::Result<()> {
        let rest = self
            .anchor
            .as_ref()
            .and_then(|anchor| anchor.unsettled().map(<[Line<'static>]>::to_vec));
        match rest {
            Some(rest) => self.repaint_anchor(rest),
            None => Ok(()),
        }
    }

    /// A frame's share of the anchored block: repaint it in the pose the
    /// loop asked for, if the screen does not already show it — or, for a
    /// block the loop released or one a scroll has carried (even partly)
    /// off the top, forget it. Both leave it at its rest rows: a released
    /// block is repainted to them here, and one that scrolled was settled
    /// before the scroll.
    fn paint_anchor(&mut self) -> io::Result<()> {
        let Some(anchor) = &mut self.anchor else {
            return Ok(());
        };
        let gone = anchor.written() && anchor.top(self.view.y).is_none();
        let last = anchor.released() || gone;
        if let Some(lines) = anchor.take_due() {
            self.repaint_anchor(lines)?;
        }
        if last {
            self.anchor = None;
        }
        Ok(())
    }

    /// Commit `lines` into scrollback above the live region: draw them into
    /// the rows from `from` down, scrolling the rows of `floor` up only as
    /// much as they need, and leave the region's rows to the repaint that
    /// follows in the same frame — stale, never blanked
    /// (`docs/architecture/slow-stream.md`). Returns the row under the last
    /// one written. A port of ratatui's portable `insert_before`, whose
    /// floor is always the whole screen; [`Moves`] gives it a nearer one.
    ///
    /// `fresh` says that every row written lands on a blank one, so what a
    /// row leaves blank past its last cell needs no writing.
    fn write_above(
        &mut self,
        mut lines: Vec<Line<'static>>,
        mut from: u16,
        floor: Floor,
        fresh: bool,
    ) -> io::Result<u16> {
        // One commit can exceed u16 rows (a multi-megabyte paste expands back
        // to its full text on send): chunk it so the `as u16` below is exact —
        // a plain cast silently wrapped, dropping almost all of the batch
        // (and exactly 65,536 lines dropped everything via the height == 0
        // early-return).
        while lines.len() > usize::from(u16::MAX) {
            let tail = lines.split_off(usize::from(u16::MAX));
            from = self.write_above_chunk(lines, from, floor, fresh)?;
            lines = tail;
        }
        self.write_above_chunk(lines, from, floor, fresh)
    }

    /// One ≤ `u16::MAX`-row batch of [`write_above`] — the whole commit in the
    /// common case, and none of one in a frame that only makes room for the
    /// region.
    ///
    /// [`write_above`]: InlineViewport::write_above
    fn write_above_chunk(
        &mut self,
        lines: Vec<Line<'static>>,
        from: u16,
        floor: Floor,
        fresh: bool,
    ) -> io::Result<u16> {
        let height = lines.len() as u16;
        // A zero-row screen (a tiling WM mid-animation can report one) has
        // nowhere to draw *and* nowhere to scroll from: the screenful loop
        // below would spin forever on `to_draw = remaining.min(0)`. Drop the
        // batch — nothing can be shown at this size, and the resize back to a
        // real height purge-rebuilds the whole conversation from history.
        if floor.margin == 0 {
            return Ok(from);
        }
        // The rows are rendered as they are written, a slice at a time
        // through one scratch buffer — never the whole batch as one buffer,
        // which at ~40 bytes a cell made a 10,000-row rebuild 50–80 MB
        // (`draw_rendered`, `docs/performance/memory.md`).
        let mut rows = lines.into_iter().peekable();
        let mut scratch = Buffer::empty(Rect::default());

        // i32 so the running sums never underflow/overflow a u16.
        let mut drawn: i32 = from.into();
        let mut remaining: i32 = height.into();
        let reserve: i32 = floor.reserve.into();
        let margin: i32 = floor.margin.into();

        // Draw as many rows as the margin holds, scrolling up minimally, until
        // the rest of the batch plus the region's rows fits — so the final
        // batch is a single draw.
        while remaining > 0 && remaining + reserve > margin {
            let to_draw = remaining.min(margin);
            let scroll = 0.max(drawn + to_draw - margin);
            self.scroll_rows(floor.margin, scroll as u16)?;
            self.draw_rendered(
                (drawn - scroll) as u16,
                to_draw as u16,
                &mut rows,
                &mut scratch,
                fresh,
            )?;
            drawn += to_draw - scroll;
            remaining -= to_draw;
        }
        let scroll = 0.max(drawn + remaining + reserve - margin);
        self.scroll_rows(floor.margin, scroll as u16)?;
        self.draw_rendered(
            (drawn - scroll) as u16,
            remaining as u16,
            &mut rows,
            &mut scratch,
            fresh,
        )?;
        drawn += remaining - scroll;
        Ok(drawn as u16)
    }

    /// Sync the tracked live-region `height` *without* redrawing, just before the
    /// final [`insert_before`]s when a reply ends.
    ///
    /// The streaming strip (preview + gap) is drawn *above* the box, so it inflates
    /// the viewport height while a reply streams. When the reply finishes that strip
    /// clears, but the queued lines' flush reserves `self.view.height` rows *below*
    /// them to keep the viewport on screen — so if it still counted the strip it
    /// would over-scroll, and the box would rise as the strip cleared, leaving blank
    /// rows beneath it. Reseating the height to the idle box first lets the
    /// committed final line + spacer replace the strip's rows in place and the box
    /// stay put. (The flush happens at the next [`draw`] and uses the *latest*
    /// tracked height, so this reseat covers every line queued this turn-end.)
    ///
    /// [`insert_before`]: InlineViewport::insert_before
    /// [`draw`]: InlineViewport::draw
    pub fn set_view_height(&mut self, height: u16) {
        self.view.height = height.clamp(1, self.screen.height.max(1));
    }

    /// Purge the terminal scrollback and clear the whole visible screen with a
    /// single ANSI sequence — a port of codex's
    /// `clear_scrollback_and_visible_screen_ansi`. Reset the scroll region + SGR
    /// state (`ESC [ r`, `ESC [ 0 m`), home the cursor (`ESC [ H`), clear the
    /// screen (`ESC [ 2 J`, ED2), purge the scrollback (`ESC [ 3 J`, ED3), then
    /// home again. Emitted as one write because some terminals (Terminal.app,
    /// Warp) don't reliably drop scrollback when the clear and the purge are
    /// separate backend commands. Invalidates `prev` so the next paint redraws in
    /// full. Called by [`reflow`], inside its synchronized update, so the
    /// purge and the rebuild land as one atomic frame.
    ///
    /// [`reflow`]: InlineViewport::reflow
    fn clear_scrollback_and_screen(&mut self) -> io::Result<()> {
        write!(self.backend, "\x1b[r\x1b[0m\x1b[H\x1b[2J\x1b[3J\x1b[H")?;
        self.prev = None;
        // A blank screen holds no painted region for the rebuild's paint to
        // clear beneath (the rebuild's own scrolls keep it at zero).
        self.painted_bottom = 0;
        self.pictured = false;
        // The purge takes the pictures with it: a kitty placement transmits
        // its pixels once per encoded protocol, so one that outlived the
        // purge would place an image the terminal may already have dropped.
        // Re-encoding is the price of a rebuild that is actually correct —
        // and the rebuild is re-measuring every picture for the new width
        // anyway (`docs/rendering/images.md`).
        self.images.invalidate();
        Ok(())
    }

    /// The terminal's size, when it is no longer the one this viewport knows.
    ///
    /// A resize is an event of the `EventStream`, which hears `SIGWINCH` only
    /// from its creation on. One that lands while the app is still starting
    /// is therefore lost, so the loop asks once, before its first read
    /// (`docs/architecture/design.md`, the third invariant).
    #[must_use]
    pub fn unheard_resize(&self) -> Option<(u16, u16)> {
        let size = self.backend.size().ok()?;
        ((size.width, size.height) != (self.screen.width, self.screen.height))
            .then_some((size.width, size.height))
    }

    /// Note a new terminal size. Returns whether the size changed at all — any
    /// change forces the conversation repaint (see [`reflow`]): a width change
    /// stales every wrapped line, and a height change moves the screen contents
    /// out from under the tracked viewport row (the emulator scrolls or clips
    /// to fit the new height), so repainting from history is the only way to
    /// reseat the box. The tracked viewport is also pulled back inside the new
    /// screen here (codex re-clamps its insert area the same way), so even a
    /// draw that lands before that repaint can't chase an off-screen row and
    /// scroll a screenful of stale rows into scrollback.
    ///
    /// [`reflow`]: InlineViewport::reflow
    pub fn resized(&mut self, width: u16, height: u16) -> bool {
        let changed = (width, height) != (self.screen.width, self.screen.height);
        self.screen = Rect::new(0, 0, width, height);
        let view_height = self.view.height.clamp(1, height.max(1));
        let view_top = self.view.y.min(height.saturating_sub(view_height));
        self.view = Rect::new(0, view_top, width, view_height);
        // The emulator moved the painted rows to fit the new height; clamp
        // the painted-bottom note inside it (the forced repaint that follows
        // re-records the real one).
        self.painted_bottom = self.painted_bottom.min(height);
        self.prev = None; // geometry moved under us; repaint in full next draw
        // Changed dimensions move the rows above the region too. The purge
        // rebuild writes the banner and declares its anchor again. A same-size
        // notification gets no rebuild, so keep its anchor or the greeting
        // can freeze halfway through (`docs/screen/mascot-animation.md`).
        // What the scrollback is owed was wrapped for the old width, and is
        // owed again by that rebuild.
        if changed {
            self.anchor = None;
            self.backlog = None;
        }
        // …and the alt screen the emulator just reflowed under us. The area
        // check in `overlay_paint` is NOT enough on its own: a resize burst can
        // coalesce into one frame (`on_resize` asks for a frame, but the
        // scheduler's floor is 8ms), so the net size can land back on the one
        // the baseline records while the terminal clipped and regrew the
        // alternate screen in between — diffing against that baseline would
        // leave the vacated rows stale until the overlay was closed. Dropping
        // it unconditionally, `changed` or not, costs one full repaint.
        self.overlay_prev = None;
        changed
    }

    /// Rebuild the whole screen from the conversation `tail` re-wrapped to the
    /// current width (a resize, `/clear`, a history rewind) **and** the live
    /// region, in one synchronized frame: purge the terminal scrollback and
    /// clear the screen (codex's `clear_scrollback_and_visible_screen_ansi` —
    /// nothing stale or duplicated survives, and the emulator's own reflowed
    /// copies of the old rows go with it), seat the viewport at the top, write
    /// the tail so it fills the screen and scrolls the overflow into the
    /// now-empty scrollback, then paint the box at its final position —
    /// atomically, so the rebuilt screen never flashes without the box
    /// (`docs/architecture/flicker.md`). The caller passes the **full** history as the
    /// tail, since the purge dropped everything.
    ///
    /// Lines still queued by [`insert_before`] are **dropped**, not flushed:
    /// the tail regenerates everything pending from history (the caller resets
    /// its `committed` count), so flushing them too would duplicate. (An
    /// ordinary overlay return never comes here — it *flushes* its queue
    /// through [`draw`] instead, keeping the terminal's own scrollback.)
    ///
    /// [`insert_before`]: InlineViewport::insert_before
    /// [`draw`]: InlineViewport::draw
    pub fn reflow(
        &mut self,
        tail: Vec<Line<'static>>,
        height: u16,
        render: impl FnOnce(Rect, &mut Buffer),
        app: &App,
    ) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        let height = height.clamp(1, self.screen.height.max(1));
        // Take, don't clear: `clear` keeps the Vec's high-water capacity for
        // the rest of the session (a turn that streamed under an overlay can
        // queue thousands of rows), while the flush path's `mem::take` already
        // releases it — the rebuild drops the stale queue the same way.
        drop(std::mem::take(&mut self.pending));
        // The purge takes the anchored block's rows with everything else;
        // the caller declares the banner this rebuild writes, when it still
        // stands over an empty conversation (`docs/screen/mascot-animation.md`).
        self.anchor = None;
        // An earlier rebuild's rows still to be written are in this one's.
        self.backlog = None;
        // A modal open right now takes its seat by this rebuild's real write —
        // note it (`modal_scrolled`): the close must purge-rebuild or its
        // collapse strands the box above the rows it vacates. Recording this
        // HERE, at the one place every full rebuild goes through, is what
        // keeps every rebuild source honest — the resize purge and the
        // Ctrl+O / Ctrl+D / agent-view returns alike (`docs/tools/permissions.md`).
        self.modal_scrolled |= ui::region_is_modal(app);
        self.begin_frame()?;
        // Hide the cursor before the rebuild (see [`draw`]): a reflow homes the
        // cursor to the top (`clear_scrollback_and_screen`'s `ESC[H`, or
        // `write_above`'s scroll) before `paint_frame` re-seats it on the prompt.
        // Left shown, that top-then-prompt jog is exactly what makes kitty's
        // cursor-trail streak down from the top on a resize / `/clear`. `Purge`
        // even emits its clear as a bare `write!` outside the diff, so hiding
        // here is the only thing that keeps the cursor out of that jog.
        queue!(self.backend, Hide)?;
        let painted = self.paint_reflow(tail, height, render, app);
        let ended = queue!(self.backend, EndSynchronizedUpdate);
        self.prev = Some(painted?);
        ended?;
        self.flush_frame()
    }

    /// [`reflow`] the screen first: the rows of `tail` it has room for and
    /// the live region under them go out in one frame, and the rest is owed
    /// to the terminal's scrollback, for [`refill_scrollback`] to write
    /// between the frames that follow. A whole conversation is megabytes,
    /// and all of it stood between a rewind and the screen it led to
    /// (`docs/architecture/scrollback-refill.md`).
    ///
    /// `tail` is the conversation's end. Where rows `above` it are still
    /// being rendered it is a screenful at least, and nothing owed is written
    /// before those come in through [`hand_scrollback`]. Where there are none
    /// and it is no more than a screenful over what fits, all of it is
    /// written at once, as [`reflow`] does. Only for a terminal whose
    /// scrollback [can be refilled](Self::can_refill_scrollback).
    ///
    /// [`reflow`]: InlineViewport::reflow
    /// [`refill_scrollback`]: InlineViewport::refill_scrollback
    /// [`hand_scrollback`]: InlineViewport::hand_scrollback
    pub fn reflow_screen(
        &mut self,
        mut tail: Vec<Line<'static>>,
        above: bool,
        height: u16,
        render: impl FnOnce(Rect, &mut Buffer),
        app: &App,
    ) -> io::Result<()> {
        let screen = usize::from(self.screen.height);
        let room = screen.saturating_sub(usize::from(height.max(1)));
        let surplus = tail.len().saturating_sub(room);
        if !self.can_refill_scrollback() || (!above && surplus <= screen) {
            return self.reflow(tail, height, render, app);
        }
        let page = tail.split_off(surplus);
        let backlog = Backlog::new(above, tail, &page);
        self.reflow(page, height, render, app)?;
        self.backlog = Some(backlog);
        Ok(())
    }

    /// Whether this terminal's scrollback can be written after its screen
    /// ([`reflow_screen`]): it keeps what scrolls off inside margins
    /// (`margins_keep_scrollback`), the screen has rows to pass it through,
    /// and no picture is drawn over the cells for those rows to cut.
    ///
    /// [`reflow_screen`]: InlineViewport::reflow_screen
    #[must_use]
    pub fn can_refill_scrollback(&self) -> bool {
        !self.headless
            && self.margins
            && self.screen.width > 0
            && self.screen.height > OWED_ROWS
            && !self.images.draws_over_cells()
    }

    /// Whether the terminal's scrollback is still owed rows
    /// ([`reflow_screen`]).
    ///
    /// [`reflow_screen`]: InlineViewport::reflow_screen
    #[must_use]
    pub const fn owes_scrollback(&self) -> bool {
        self.backlog.is_some()
    }

    /// Whether [`refill_scrollback`] has something to write and a screen to
    /// write it behind: the rows owed are here, and the terminal shows what
    /// this viewport last painted.
    ///
    /// [`refill_scrollback`]: InlineViewport::refill_scrollback
    #[must_use]
    pub fn takes_scrollback(&self) -> bool {
        self.prev.is_some() && self.backlog.as_ref().is_some_and(Backlog::is_here)
    }

    /// The rows above everything [`reflow_screen`] was given, now that they
    /// are rendered. Dropped where nothing is owed any more: a rebuild or a
    /// resize has overtaken the one they were rendered for.
    ///
    /// [`reflow_screen`]: InlineViewport::reflow_screen
    pub fn hand_scrollback(&mut self, rows: ui::ScrollbackRows) {
        if let Some(backlog) = &mut self.backlog {
            backlog.hand(rows);
        }
    }

    /// Write the next rows the scrollback is owed, about `bytes` of them,
    /// and leave the screen as it was: a frame of its own, for between two
    /// others. Nothing is written while the oldest rows are still being
    /// rendered, nor while the terminal shows something this viewport hasn't
    /// painted (an overlay, or a screen the next [`draw`] paints anew).
    ///
    /// [`draw`]: InlineViewport::draw
    pub fn refill_scrollback(&mut self, bytes: usize) -> io::Result<()> {
        if self.takes_scrollback() {
            self.write_owed(bytes)?;
        }
        Ok(())
    }

    /// Everything still owed, on the way out: the terminal is about to be
    /// given back, its scrollback whole. Rows that were never handed over
    /// are given up for the ones under them.
    fn settle_scrollback(&mut self) -> io::Result<()> {
        if let Some(backlog) = &mut self.backlog {
            backlog.give_up();
        }
        while self.backlog.is_some() {
            self.write_owed(LAST_SLICE_BYTES)?;
        }
        Ok(())
    }

    /// One slice of what the scrollback is owed, about `bytes` long: write
    /// the rows through the screen's first [`OWED_ROWS`], off the top of
    /// which margins send them into the scrollback, and put back what stood
    /// there.
    fn write_owed(&mut self, bytes: usize) -> io::Result<()> {
        // Out of the viewport while its rows are written: they are the ones
        // the scrollback takes next, so the scrolls are real
        // ([`scroll_rows`](Self::scroll_rows)).
        let Some(mut backlog) = self.backlog.take() else {
            return Ok(());
        };
        let rows = backlog.next(bytes);
        let written = if rows.is_empty() {
            Ok(())
        } else {
            self.paint_owed(rows, &backlog)
        };
        if !backlog.is_paid() {
            self.backlog = Some(backlog);
        }
        written
    }

    /// The frame of [`write_owed`](Self::write_owed), in one synchronized
    /// update with the cursor hidden, as every frame is.
    ///
    /// The margins stay set for the whole slice: tmux sends its own terminal
    /// what stands inside them at every change of them, and of a row that has
    /// come and gone in between next to nothing.
    fn paint_owed(&mut self, rows: Vec<Line<'static>>, backlog: &Backlog) -> io::Result<()> {
        queue!(self.backend, BeginSynchronizedUpdate, Hide)?;
        self.clear_rows(0, OWED_ROWS)?;
        write!(self.backend, "\x1b[1;{OWED_ROWS}r")?;
        let mut rows = rows.into_iter().peekable();
        let mut scratch = Buffer::empty(Rect::default());
        while rows.peek().is_some() {
            let filled = u16::try_from(rows.len()).map_or(OWED_ROWS, |n| n.min(OWED_ROWS));
            self.draw_rendered(0, filled, &mut rows, &mut scratch, true)?;
            self.queue_cursor(0, OWED_ROWS - 1)?;
            for _ in 0..filled {
                queue!(self.backend, Print("\n"))?;
            }
        }
        write!(self.backend, "\x1b[r")?;
        self.repaint_first_rows(backlog)?;
        if let Some((x, y, shown)) = self.seat {
            self.queue_cursor(x, y)?;
            if shown {
                queue!(self.backend, Show)?;
            }
        }
        queue!(self.backend, EndSynchronizedUpdate)?;
        Backend::flush(&mut self.backend)
    }

    /// Put the screen's first [`OWED_ROWS`] back on blank rows: the
    /// conversation's, then the live region's where it stands that high.
    fn repaint_first_rows(&mut self, backlog: &Backlog) -> io::Result<()> {
        let page: Vec<Line<'static>> = backlog
            .page()
            .take(usize::from(OWED_ROWS))
            .cloned()
            .collect();
        let from = u16::try_from(page.len()).unwrap_or(OWED_ROWS);
        self.draw_page(0, page)?;
        let Some(shown) = self.prev.take() else {
            return Ok(());
        };
        let rows = (OWED_ROWS - from).min(shown.area.height);
        let painted = self
            .draw_lines(from, rows, &shown.content, true)
            .map(|_rest| ());
        self.prev = Some(shown);
        painted
    }

    /// Write `rows` of the conversation on blank screen rows from `y` down.
    fn draw_page(&mut self, y: u16, rows: Vec<Line<'static>>) -> io::Result<()> {
        let count = u16::try_from(rows.len()).unwrap_or(u16::MAX);
        let mut rows = rows.into_iter().peekable();
        let mut scratch = Buffer::empty(Rect::default());
        self.draw_rendered(y, count, &mut rows, &mut scratch, true)
    }

    /// A frame's share of what the scrollback is owed: the rows it moved off
    /// the top of the screen are owed too, under the rest, and the screen's
    /// first row, which stood still while they left
    /// ([`shift_rows`](Self::shift_rows)), is written as what stands there
    /// now.
    fn keep_page(&mut self) -> io::Result<()> {
        let top = self.view.y;
        let Some(backlog) = &mut self.backlog else {
            return Ok(());
        };
        if !backlog.keep(top) {
            return Ok(());
        }
        // None where the region has the whole screen, which painted it.
        let Some(first) = backlog.page().next().cloned() else {
            return Ok(());
        };
        self.clear_rows(0, 1)?;
        self.draw_page(0, vec![first])
    }

    /// The body of one [`reflow`] frame, bracketed by its synchronized update:
    /// purge, rebuild the screen from the `tail`, and paint the live region
    /// below it. Returns the painted buffer for `prev`.
    ///
    /// [`reflow`]: InlineViewport::reflow
    fn paint_reflow(
        &mut self,
        tail: Vec<Line<'static>>,
        height: u16,
        render: impl FnOnce(Rect, &mut Buffer),
        app: &App,
    ) -> io::Result<Buffer> {
        // Purge scrollback + clear the whole screen up front (codex's
        // clear_scrollback_and_visible_screen_ansi). `write_above` then
        // rebuilds the full tail into the freshly-blank screen, scrolling any
        // overflow into the now-empty scrollback — no duplicated or stale row
        // can survive.
        self.clear_scrollback_and_screen()?;
        self.queue_cursor(0, 0)?;
        self.prev = None; // the screen is being rebuilt out from under `prev`
        self.view = Rect::new(0, 0, self.screen.width, height);
        let floor = Floor {
            margin: self.screen.height,
            reserve: height,
        };
        // Onto a screen just cleared, with no region on it to scroll along.
        self.view.y = self.write_above(tail, 0, floor, true)?;
        // `write_above` seated the viewport just below the tail; paint the live
        // region there in this same frame (a no-op repin — no scroll, no vacated
        // rows; `prev` is `None`, so `paint_frame` blits in full).
        let repin = ui::Repin {
            scroll_up: 0,
            top: self.view.y,
            clear_below: 0,
        };
        let buf = self.render_region(self.view, render);
        self.paint_frame(&buf, &repin, height, app)?;
        Ok(buf)
    }

    /// Start the update before switching buffers. Even a frame that spills
    /// the writer's buffer cannot present an empty overlay or a stale chat.
    fn begin_frame(&mut self) -> io::Result<()> {
        queue!(self.backend, BeginSynchronizedUpdate)?;
        match self.pending_switch {
            Some(ScreenSwitch::Enter) => {
                // Arm the panic hook before a partial write can switch screens.
                OVERLAY_ACTIVE.store(true, Ordering::SeqCst);
                queue!(
                    self.backend,
                    Hide,
                    EnterAlternateScreen,
                    CrosstermClear(CrosstermClearType::All)
                )?;
            }
            Some(ScreenSwitch::Leave) => queue!(self.backend, LeaveAlternateScreen)?,
            None => {}
        }
        Ok(())
    }

    fn flush_frame(&mut self) -> io::Result<()> {
        Backend::flush(&mut self.backend)?;
        // A failed return still needs restore() or the panic hook to leave.
        if let Some(ScreenSwitch::Leave) = self.pending_switch.take() {
            OVERLAY_ACTIVE.store(false, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Prepare the alternate screen. The first [`draw_overlay`](Self::draw_overlay)
    /// switches, clears and paints it in one frame. Until then the inline
    /// conversation stays visible, however long the first render takes.
    pub fn enter_overlay(&mut self) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        self.pending_switch = Some(ScreenSwitch::Enter);
        self.prev = None;
        self.overlay_prev = None;
        // The pictures don't come along either (`docs/rendering/images.md`): kitty keeps
        // a *separate image store per screen buffer*, so one transmitted on
        // the primary screen is not addressable from the alternate one and
        // its placeholders resolve to nothing — reserved rows with no picture
        // in them. Following the switch is what makes the first overlay frame
        // transmit afresh onto *this* screen.
        self.images.enter_screen(true);
        Ok(())
    }

    /// The next inline draw or rebuild leaves the alternate screen inside
    /// the update that catches up on everything that streamed under it.
    pub fn exit_overlay(&mut self) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        // A zero-sized terminal may have skipped the first overlay paint.
        self.pending_switch = match self.pending_switch {
            Some(ScreenSwitch::Enter) => None,
            _ => Some(ScreenSwitch::Leave),
        };
        self.prev = None; // returning to a screen the inline view will repaint
        // A re-entry clears the alternate screen and starts over.
        self.overlay_prev = None;
        // Back on the primary screen, whose image store the overlay never
        // touched — so its encodings are still good and the return costs no
        // upload at all (`docs/rendering/images.md`).
        self.images.enter_screen(false);
        Ok(())
    }

    /// Paint a full-screen `render` onto the alternate screen (used for the
    /// tool-output overlay).
    ///
    /// **Diffed against the previous frame** (`overlay_updates`): only the
    /// cells that actually changed reach the terminal, and an unchanged frame
    /// reaches it not at all — no cells, and no synchronized-update or
    /// cursor-move escapes either, so a still page is silence on the wire.
    /// That silence is what lets the user select and copy text in the Ctrl+O /
    /// Ctrl+D views **while a turn streams**: a terminal drops a mouse
    /// selection when the cells under it are rewritten, and this used to
    /// re-serialize the whole screen on every one of up to 120 frames a second
    /// (`docs/architecture/overlay-repaint.md`).
    ///
    /// With no baseline — the first frame after [`enter_overlay`], a
    /// resize, or a write that failed part-way — it falls back to painting
    /// every cell of the screen, so empty rows are blanked and no separate
    /// clear is needed between frames.
    ///
    /// [`enter_overlay`]: InlineViewport::enter_overlay
    pub fn draw_overlay(&mut self, render: impl FnOnce(Rect, &mut Buffer)) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        if self.screen.width == 0 || self.screen.height == 0 {
            return Ok(());
        }
        let mut buf = Buffer::empty(self.screen);
        render(self.screen, &mut buf);
        // Stamp before the diff, so the baseline describes the picture too and
        // a still page stays silent (`docs/rendering/images.md`, `docs/architecture/overlay-repaint.md`).
        self.images.stamp(&mut buf);
        let paint = overlay_paint(self.overlay_prev.as_ref(), &buf);
        // Nothing moved: emit NOTHING. Not a cell, not a synchronized-update
        // bracket, not a cursor move — the whole point is that a terminal
        // holding a selection over this page sees no write at all. (Skipping
        // the Hide here is safe: the alternate screen is always entered with a
        // Full frame right behind it, which asserts it.)
        if matches!(paint, OverlayPaint::Unchanged) {
            return Ok(());
        }
        // The policy seat for the hidden cursor: just past the frame's last
        // glyph — the closing `q/esc/… to quit` hint (see below).
        let (seat_x, seat_y) = ui::overlay_cursor_seat(&buf);
        // Atomic frame (see `draw`): the overlay swaps in one shot, so scrolling it
        // never tears.
        self.begin_frame()?;
        // Re-assert the hide here so a terminal that resets cursor
        // visibility on the buffer switch can't leave it visible to trail across
        // the full-screen redraw. Only the inline paint on return re-seats
        // the cursor on the prompt and shows it again.
        queue!(self.backend, Hide)?;
        let drawn = match paint {
            OverlayPaint::Diff(updates) => self.draw_cells(updates.into_iter()),
            // No comparable frame on screen: every visible cell goes out,
            // minus the wide-glyph shadows.
            _ => {
                let width = self.screen.width as usize;
                self.draw_cells(visible_cells(&buf.content, width, Position::new(0, 0)))
            }
        };
        // Seat the (hidden) cursor at the end of the overlay's last text —
        // the closing `q/esc/… to quit` hint ([`ui::overlay_cursor_seat`])
        // — instead of leaving it wherever the cell paint ended (the blank
        // bottom-right corner). The hide keeps it invisible, but a terminal
        // with a cursor-move animation still animates toward the seat, so
        // opening Ctrl+O / Ctrl+D used to streak the animation to nowhere;
        // now it lands on the hint. The inline `paint_frame` seats its
        // cursor the same way, via [`ui::cursor_position`].
        let seated = self.queue_cursor(seat_x, seat_y);
        let ended = queue!(self.backend, EndSynchronizedUpdate);
        let painted = drawn
            .and(seated)
            .and(ended)
            .and_then(|()| self.flush_frame());
        // Keep this frame as the next one's baseline — but only if it landed
        // whole. A write that failed part-way leaves the alternate screen in a
        // state no buffer describes, so drop the baseline and let the next
        // frame repaint in full rather than diff against a fiction.
        self.overlay_prev = painted.is_ok().then_some(buf);
        painted
    }

    /// Stop the focus reports, ahead of everything else a quit does. Nothing
    /// reads the terminal once it has begun, and a `SessionEnd` hook can hold
    /// it for two seconds: the report of a window switched to meanwhile would
    /// be typed into the shell (`docs/slash-commands/recap.md`).
    /// [`restore`](Self::restore) stops them too, for an exit that never came
    /// through here.
    pub fn stop_focus_reports(&mut self) {
        #[cfg(unix)]
        let _ = execute!(self.backend, DisableFocusChange);
    }

    /// Leave raw mode and drop the cursor just below the live region so the shell
    /// prompt returns directly under it (not at the screen bottom, which would
    /// leave a blank gap when the box is anchored near the top), with the
    /// conversation left intact above. If the Ctrl+O overlay is somehow still
    /// up (an error exit that never reached [`exit_overlay`]), the alternate
    /// screen is left first — see `OVERLAY_ACTIVE`.
    ///
    /// [`exit_overlay`]: InlineViewport::exit_overlay
    pub fn restore(&mut self) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        // Safety net for exits that break out of the event loop with the
        // Ctrl+O overlay still up (stdin closing, an EventStream error — paths
        // that never reach main's exit_overlay calls): leave the alternate
        // screen FIRST, so everything below — the pending flush, the mode
        // resets, the cursor placement — lands on the primary screen instead
        // of stranding the shell in the alt screen. The primary screen still
        // holds the inline conversation exactly as the overlay left it (the
        // overlay defers commits and never moves the viewport), so `self.view`
        // remains valid for the normal cursor-placement dance below. A no-op
        // on the clean path, where the return flush already cleared the flag.
        if OVERLAY_ACTIVE.swap(false, Ordering::SeqCst) {
            let _ = execute!(self.backend, LeaveAlternateScreen);
        }
        // A quit can land between an `insert_before` and the draw tick that would
        // have flushed it (e.g. a notice, then an instant Ctrl+C): write any queued
        // lines now so committed content is never lost with the session. No
        // frame repaints the region on the way out, so the flush would leave
        // the old box's rows shifted and torn where the region now sits —
        // blank them, which is what `write_above`'s own clear did for this
        // one path before commits repainted in place (`docs/architecture/slow-stream.md`).
        // A quit mid-blink must not leave the banner's eyes shut on the dead
        // screen: back to its rest rows, then let it go
        // (`docs/screen/mascot-animation.md`).
        self.settle_anchor()?;
        // The rows a rebuild still owes the scrollback go in first: they are
        // older than anything queued.
        self.settle_scrollback()?;
        let flushed = !self.pending.is_empty();
        self.flush_pending()?;
        self.anchor = None;
        if flushed {
            self.backend
                .set_cursor_position(Position::new(0, self.view.y))?;
            self.backend.clear_region(ClearType::AfterCursor)?;
        }
        // Pop the keyboard-enhancement flags we pushed in `init` (while still in
        // raw mode) so the parent shell doesn't inherit enhanced key reporting.
        if self.keyboard_enhanced {
            let _ = execute!(self.backend, PopKeyboardEnhancementFlags);
        }
        // Turn focus reporting and bracketed paste back off (while still in
        // raw mode) so the parent shell doesn't inherit them.
        #[cfg(unix)]
        let _ = execute!(self.backend, DisableFocusChange, DisableBracketedPaste);
        match ui::restore_cursor_row(self.view.y, self.view.height, self.screen.height) {
            // Room below the box: land there and wipe anything beneath it (there
            // shouldn't be any — the box is the bottom-most content) so the prompt
            // resumes on a clean line right under the box.
            Some(row) => {
                self.backend.set_cursor_position(Position::new(0, row))?;
                self.backend.clear_region(ClearType::AfterCursor)?;
                self.backend.show_cursor()?;
                disable_raw_mode()?;
            }
            // The box occupies the last screen row: a newline scrolls it up one
            // and lands the shell prompt at the bottom.
            None => {
                self.backend
                    .set_cursor_position(Position::new(0, self.screen.height.saturating_sub(1)))?;
                self.backend.show_cursor()?;
                disable_raw_mode()?;
                write!(self.backend, "\r\n")?;
            }
        }
        Backend::flush(&mut self.backend)
    }

    /// Emit cells to the backend, bracketing link-marked runs with the OSC 8
    /// hyperlink escape so a wrapped URL opens whole (`docs/rendering/links.md`). The
    /// single choke point **every** cell-writing path goes through —
    /// scrollback commits + `reflow` ([`draw_lines`]), the live-region blit
    /// and diff ([`paint_frame`]), and the alt-screen overlay
    /// ([`draw_overlay`]) — so a link stays clickable wherever its cells are
    /// painted, and the id carrier is *always* stripped before the terminal
    /// could show it as a real underline colour (the `visible_cells` rule:
    /// missing one path leaves the bug alive in that view alone). Unmarked
    /// runs pass through untouched.
    ///
    /// [`draw_lines`]: InlineViewport::draw_lines
    /// [`paint_frame`]: InlineViewport::paint_frame
    /// [`draw_overlay`]: InlineViewport::draw_overlay
    fn draw_cells<'a>(
        &mut self,
        content: impl Iterator<Item = (u16, u16, &'a Cell)>,
    ) -> io::Result<()> {
        let mut run: Vec<(u16, u16, &'a Cell)> = Vec::new();
        let mut run_id: Option<u32> = None;
        for item in content {
            let id = links::carrier_id(item.2.underline_color);
            // A link is opened on every row it stands on, also when a frame
            // writes nothing between two of them.
            let next_row = id.is_some() && run.last().is_some_and(|last| last.1 != item.1);
            if id != run_id || next_row {
                self.flush_cell_run(&run, run_id)?;
                run.clear();
                run_id = id;
            }
            // A cell carrying a graphics protocol's whole escape sequence
            // (`ForcedWidth` — one column on screen, hundreds of bytes on the
            // wire; `docs/rendering/images.md`) can leave the cursor anywhere: a sixel
            // placement clears its area row by row first, and the writer only
            // re-addresses a cell that isn't adjacent to the one before it. So
            // the run ends *behind* the blob, and the next cell starts a fresh
            // one — which always opens with a cursor move.
            let blob = matches!(item.2.diff_option, CellDiffOption::ForcedWidth(_));
            run.push(item);
            if blob {
                self.flush_cell_run(&run, run_id)?;
                run.clear();
            }
        }
        self.flush_cell_run(&run, run_id)
    }

    /// One grouped run of [`draw_cells`]: a marked run goes out between an
    /// [`links::osc8_open`]/[`links::OSC8_CLOSE`] pair. Hyperlinks attach per
    /// printed cell in every terminal, so re-painting any subset of a link
    /// (the diff path) re-links exactly those cells and the rest keep theirs.
    /// With hyperlinks off — the env gate, or an id this process never
    /// interned — only those escapes are skipped: the carrier is stripped
    /// either way, [`write_cells`] never writing an underline colour.
    ///
    /// [`draw_cells`]: InlineViewport::draw_cells
    fn flush_cell_run(&mut self, run: &[(u16, u16, &Cell)], id: Option<u32>) -> io::Result<()> {
        if run.is_empty() {
            return Ok(());
        }
        let open = id
            .filter(|_| self.hyperlinks)
            .and_then(|id| links::link_url(id).map(|url| links::osc8_open(id, &url)));
        if let Some(open) = &open {
            write!(self.backend, "{open}")?;
        }
        write_cells(&mut self.backend, run)?;
        if open.is_some() {
            write!(self.backend, "{}", links::OSC8_CLOSE)?;
        }
        Ok(())
    }

    // --- low-level helpers (ports of ratatui's inline-viewport primitives) ---

    /// Scroll the whole screen up `n` rows by appending lines at the bottom, so
    /// the rows that fall off the top enter the terminal's real scrollback.
    /// Everything painted moves up with them, the last painted region's
    /// bottom included — `painted_bottom` is a screen row, so it is carried
    /// here, at the one place the screen scrolls.
    fn scroll_up(&mut self, n: u16) -> io::Result<()> {
        if n > 0 {
            if self.backlog.is_some() {
                self.shift_rows(self.screen.height, n)?;
            } else {
                self.queue_cursor(0, self.screen.height.saturating_sub(1))?;
                // Queued, where the backend's `append_lines` would flush: the
                // scroll and the repaint it makes room for are one write.
                for _ in 0..n {
                    queue!(self.backend, Print("\n"))?;
                }
            }
            self.painted_bottom = self.painted_bottom.saturating_sub(n);
        }
        Ok(())
    }

    /// What a scroll of the top `margin` rows is while the scrollback is
    /// still owed the rows above them ([`Backlog`]): the same rows moved up
    /// `n`, none of them let into it. They are deleted from under the
    /// screen's first row, and that one is written again when the frame is
    /// done ([`keep_page`](Self::keep_page)). A plain scroll would not do
    /// inside any margins, since tmux keeps whatever a linefeed pushes off
    /// them, nor a delete at the first row: GNOME Terminal, xterm, Alacritty
    /// and WezTerm keep that.
    fn shift_rows(&mut self, margin: u16, n: u16) -> io::Result<()> {
        write!(self.backend, "\x1b[1;{margin}r")?;
        self.queue_cursor(0, 1)?;
        let under = margin.saturating_sub(1);
        write!(self.backend, "\x1b[{}M\x1b[r", n.min(under))
    }

    /// Scroll the top `margin` rows of the screen up `n`, the rest standing
    /// still. The margins start at the screen's first row, so the rows that
    /// fall off it enter the terminal's real scrollback as the whole screen's
    /// would ([`scroll_up`](Self::scroll_up), which this is when nothing is
    /// left to stand). They are reset at once: no other write of a frame
    /// means them.
    fn scroll_rows(&mut self, margin: u16, n: u16) -> io::Result<()> {
        if n == 0 {
            return Ok(());
        }
        if margin >= self.screen.height {
            return self.scroll_up(n);
        }
        if self.backlog.is_some() {
            return self.shift_rows(margin, n);
        }
        write!(self.backend, "\x1b[1;{margin}r")?;
        self.queue_cursor(0, margin.saturating_sub(1))?;
        for _ in 0..n {
            queue!(self.backend, Print("\n"))?;
        }
        write!(self.backend, "\x1b[r")
    }

    /// Move the cursor — queued, where the backend's `set_cursor_position`
    /// would flush on the spot. A frame is written once, at its end: a flush
    /// part-way sent the terminal a scroll, or every painted cell, ahead of
    /// the escape that closes the synchronized update (`term::output`,
    /// `docs/performance/input-latency.md`).
    fn queue_cursor(&mut self, x: u16, y: u16) -> io::Result<()> {
        queue!(self.backend, MoveTo(x, y))
    }

    /// Blank `n` rows starting at terminal row `y` — the rows a shrinking box
    /// vacates just below itself (the box is the bottom-most content, so the
    /// rows beneath it are free).
    fn clear_rows(&mut self, y: u16, n: u16) -> io::Result<()> {
        for row in y..y.saturating_add(n) {
            self.queue_cursor(0, row)?;
            queue!(
                self.backend,
                CrosstermClear(CrosstermClearType::CurrentLine)
            )?;
        }
        Ok(())
    }

    /// Write `n` rows of `cells` at terminal row `y`, returning the unused tail of
    /// the slice. Cells are addressed in absolute terminal coordinates. Queues
    /// only — the enclosing frame ([`draw`]/[`reflow`]/[`restore`]) flushes, so
    /// the commit and the live-region repaint go out in one write.
    ///
    /// [`draw`]: InlineViewport::draw
    /// [`reflow`]: InlineViewport::reflow
    /// [`restore`]: InlineViewport::restore
    fn draw_lines<'a>(
        &mut self,
        y: u16,
        n: u16,
        cells: &'a [Cell],
        fresh: bool,
    ) -> io::Result<&'a [Cell]> {
        let width = self.screen.width as usize;
        let (head, tail) = cells.split_at(width * n as usize);
        if fresh && width > 0 {
            let rows = (y..)
                .zip(head.chunks(width))
                .flat_map(|(y, row)| visible_cells(written_part(row), width, Position::new(0, y)));
            self.draw_cells(rows)?;
        } else if n > 0 {
            self.draw_cells(visible_cells(head, width, Position::new(0, y)))?;
        }
        Ok(tail)
    }

    /// Render the next `n` of `rows` (one wrapped row each) and write them at
    /// terminal row `y`, about [`commit_slice_rows`] of them at a time through
    /// `scratch` — so what a commit holds is a slice of rows however many it
    /// writes. The reserved picture blocks are stamped per slice *before* its
    /// rows are addressed: a committed image is written into the terminal's
    /// real scrollback exactly once, and scrolls with the text from then on.
    /// A slice takes a block whole ([`next_slice`]); only the edge between
    /// two draws, which a scroll separates, can cut one, and that block is
    /// drawn as two runs, each from the row offset its first carrier names,
    /// as the Ctrl+O pager draws one its window cuts (`docs/rendering/images.md`).
    fn draw_rendered(
        &mut self,
        y: u16,
        n: u16,
        rows: &mut std::iter::Peekable<impl Iterator<Item = Line<'static>>>,
        scratch: &mut Buffer,
        fresh: bool,
    ) -> io::Result<()> {
        let width = self.screen.width;
        let per_slice = usize::from(commit_slice_rows(width));
        let mut done = 0;
        while done < n {
            let left = usize::from(n - done);
            let slice = next_slice(rows, left, per_slice);
            // As many rows as were planned even if the batch ran short.
            let take = u16::try_from(slice.len().max(left.min(per_slice))).unwrap_or(n - done);
            let area = Rect::new(0, 0, width, take);
            scratch.resize(area);
            scratch.reset();
            Paragraph::new(slice).render(area, scratch);
            quiet_blanks(&mut scratch.content, usize::from(width));
            self.stamp_pictures(scratch);
            self.draw_lines(y.saturating_add(done), take, &scratch.content, fresh)?;
            done += take;
        }
        Ok(())
    }

    /// Paint a live-region `buffer` (its area is the current viewport) to the
    /// screen in one shot — the region is small, so a full repaint is cheap and
    /// flicker-free.
    fn blit(&mut self, buffer: &Buffer) -> io::Result<()> {
        let area = buffer.area;
        let width = area.width as usize;
        if width == 0 {
            return Ok(());
        }
        self.draw_cells(visible_cells(
            &buffer.content,
            width,
            Position::new(area.x, area.y),
        ))
    }
}

/// What one alternate-screen frame has to write, given the frame the overlay
/// last painted there (`prev`) and the one being drawn (`next`).
///
/// The alternate screen's answer to the inline region's diff
/// ([`InlineViewport::paint_frame`]), and it exists for the same reason plus a
/// sharper one. The overlay used to repaint in full on **every** frame, and
/// while a turn streams underneath the loop schedules up to 120 of those a
/// second (every reply event asks for one). Terminals drop an in-progress
/// mouse selection when cells inside it are **written**, not when their
/// content changes — so re-sending an identical screen at that rate made the
/// text physically unselectable: nothing could be copied out of Ctrl+O /
/// Ctrl+D until the turn finished. Ctrl+D was the plainest case, its
/// `ContextSig` ignoring the streaming length, so the page it repainted was
/// byte-identical every time.
///
/// Hence [`Unchanged`], which short-circuits [`InlineViewport::draw_overlay`]
/// before it touches the backend at all: not one cell, and none of the
/// synchronized-update or cursor-seat escapes either. A [`Full`] paint is the
/// answer whenever no comparable frame is on screen — none recorded (the
/// first paint after [`InlineViewport::enter_overlay`]), or
/// a geometry that no longer matches (`Buffer::diff` needs equal areas).
///
/// Pure, so the decision is unit-tested while the surrounding terminal I/O is
/// only smoke-covered. The diff is [`changed_cells`]', which sends a row with
/// an emoji on it as the full paint does, so a partial repaint cannot tear a
/// table the full paint gets right.
/// See `docs/architecture/overlay-repaint.md`.
///
/// [`Unchanged`]: OverlayPaint::Unchanged
/// [`Full`]: OverlayPaint::Full
fn overlay_paint<'a>(prev: Option<&Buffer>, next: &'a Buffer) -> OverlayPaint<'a> {
    match prev {
        Some(prev) if prev.area == next.area => {
            let updates = changed_cells(prev, next);
            if updates.is_empty() {
                OverlayPaint::Unchanged
            } else {
                OverlayPaint::Diff(updates)
            }
        }
        _ => OverlayPaint::Full,
    }
}

/// The cells of `next` to write over a screen that shows `prev`: what
/// [`Buffer::diff`] finds, except that a changed row is written whole
/// ([`visible_cells`]) when it holds a character terminals disagree on
/// ([`is_joined`]), or held one.
///
/// Which columns such a character fills is the terminal's to say, so what
/// changed on screen isn't only what changed in the buffer. `Buffer::diff`
/// also sends `⚠️` before the blank behind it, and a terminal that draws the
/// emoji two columns wide takes that blank as the end of it. And tmux 3.4
/// marks the column after those two as the emoji's own: not written again,
/// it is hidden, and the next border drawn there loses a cell
/// (`docs/rendering/table-streaming.md` *Wide glyphs*).
fn changed_cells<'a>(prev: &Buffer, next: &'a Buffer) -> Vec<(u16, u16, &'a Cell)> {
    let width = usize::from(next.area.width);
    let mut cells = Vec::new();
    for changed in prev.diff(next).chunk_by(|a, b| a.1 == b.1) {
        let y = changed[0].1;
        let start = usize::from(y - next.area.y) * width;
        let row = &next.content[start..start + width];
        let old = &prev.content[start..start + width];
        if old.iter().chain(row).any(is_joined) {
            cells.extend(visible_cells(row, width, Position::new(next.area.x, y)));
        } else {
            cells.extend_from_slice(changed);
        }
    }
    cells
}

/// Whether `cell` holds one wide character made of several (`⚠️`, `1️⃣`, a
/// flag, `ｶﾞ`), which terminals disagree on: how many columns it takes, and
/// which of them holds what.
fn is_joined(cell: &Cell) -> bool {
    cell.symbol().chars().nth(1).is_some() && cell.cell_width() > 1
}

/// What one inline frame paints ([`InlineViewport::draw`]).
enum LiveFrame<R> {
    /// The region as `draw` rendered it before it queued a byte — a frame
    /// with no line to flush, so the region sits where it was rendered.
    Rendered(Buffer),
    /// The render to run once the frame's commit is written: a flush moves
    /// the region, so it is rendered where the flush leaves it.
    Pending(R),
}

/// The verdict of [`overlay_paint`]: how much of an overlay frame reaches the
/// terminal.
enum OverlayPaint<'a> {
    /// Identical to the frame already on the alternate screen — write nothing,
    /// so a mouse selection over it survives.
    Unchanged,
    /// Only these cells differ from the frame on screen.
    Diff(Vec<(u16, u16, &'a Cell)>),
    /// No comparable frame on screen — emit every visible cell
    /// ([`visible_cells`]).
    Full,
}

/// The cells of a rendered buffer that should actually reach the terminal: each
/// `width`-column row's cells at their `origin`-offset coordinates, **minus the
/// cells shadowed by a preceding wide glyph** — the blank continuation cells
/// `Buffer::set_stringn` resets behind an emoji/CJK cluster (a glyph's
/// `cell_width - 1` followers).
///
/// Emitting a shadowed cell prints its `" "` one column PAST the glyph (the
/// terminal's cursor already advanced the glyph's full width), shifting the rest
/// of the row right by one per wide glyph — which misaligned every row-final
/// `│` and pushed full-width table rows past the terminal edge, where the wrap
/// "cut" the grid whenever a cell held an emoji (`docs/rendering/table-streaming.md`).
/// Skipping them mirrors ratatui's own `Buffer::diff`, whose `Terminal::flush`
/// never emits shadowed cells: the backend's position check then issues an
/// absolute `MoveTo` across the gap, so the next glyph lands on its true column
/// no matter how wide the terminal actually drew the cluster. Widths come from
/// ratatui's own [`CellWidth`] — the same measure `set_stringn` reserved the
/// shadows with — so the reservation and the skip can never disagree, and the
/// shadow is clamped to the row so it never crosses a line boundary.
///
/// One targeted exception, ported from `Buffer::diff`'s VS16 workaround:
/// terminals disagree on the width of an emoji **presentation sequence**
/// (`…\u{FE0F}`), so on one that draws it narrow a skipped shadow could keep
/// stale screen content visible beside the glyph. For a VS16-bearing wide cell
/// the shadow cells are emitted *first* (scrubbing what the glyph may not
/// cover — the backend `MoveTo`s them absolutely), then the glyph itself, drawn
/// last so it lands whole on the terminals that do render it wide.
///
/// Shared by **all three** full-cell paints — [`InlineViewport::draw_lines`]
/// (scrollback commits + `reflow`), [`InlineViewport::blit`] (live-region
/// repaints), and [`InlineViewport::draw_overlay`] (the alt-screen transcript,
/// `/resume` picker and Ctrl+D context view). Missing any one of them leaves the
/// tear alive in that view alone, which is why `smoke.sh` Phase 41 now checks
/// the inline pane *and* the Ctrl+O overlay.
fn visible_cells(
    cells: &[Cell],
    width: usize,
    origin: Position,
) -> impl Iterator<Item = (u16, u16, &Cell)> {
    let width = width.max(1);
    let at = move |i: usize| {
        (
            origin.x + (i % width) as u16,
            origin.y + (i / width) as u16,
            &cells[i],
        )
    };
    let mut i = 0usize;
    let mut queued: VecDeque<usize> = VecDeque::new(); // emission order, by index
    std::iter::from_fn(move || {
        loop {
            if let Some(j) = queued.pop_front() {
                return Some(at(j));
            }
            if i >= cells.len() {
                return None;
            }
            let cell = &cells[i];
            // A cell the graphics protocol covers must never be written: the
            // escape already painted those columns, and a space over them
            // punches a hole in the picture (`docs/rendering/images.md`). `Buffer::diff`
            // honours this itself, so only the direct-emit paths need it.
            if matches!(cell.diff_option, CellDiffOption::Skip) {
                i += 1;
                continue;
            }
            let col = i % width;
            // `Cell::cell_width`, never `cell.symbol().cell_width()`: an image
            // cell's symbol is the whole escape sequence, hundreds of bytes
            // wide as text and exactly one column on screen, and only the
            // `Cell` impl honours the `ForcedWidth` that says so.
            // Nor does the shadow reach past the cells given: a row cut to its
            // written part leaves out the blank half of a glyph it ends on,
            // over a blank row with nothing stale to scrub.
            let shadow = (cell.cell_width() as usize)
                .saturating_sub(1)
                .min(width - 1 - col)
                .min(cells.len() - 1 - i);
            if shadow > 0 && cell.symbol().contains('\u{FE0F}') {
                queued.extend(i + 1..=i + shadow); // scrub the shadow first…
            }
            queued.push_back(i); // …then the glyph itself (or the lone cell)
            i += 1 + shadow;
        }
    })
}

/// A row's cells as far as the last one that isn't blank — what of it has to
/// be written where the screen's row is blank already. A wide glyph at the end
/// loses its second cell, a blank one ([`visible_cells`]).
fn written_part(row: &[Cell]) -> &[Cell] {
    let blank = row.iter().rev().take_while(|cell| **cell == Cell::EMPTY);
    &row[..row.len() - blank.count()]
}

/// Whether the terminal is currently switched to the alternate screen (the
/// Ctrl+O overlay). The runtime sibling of the `keyboard_enhanced` flag the
/// panic hook captures — but overlay state changes after the hook is
/// installed, so it lives in a process-wide atomic instead of a captured bool.
/// Set before the first overlay paint, cleared after the return flush.
/// The panic hook and [`restore`] emit a `LeaveAlternateScreen` while set, so the exit
/// paths that never reach main's `exit_overlay` calls — a panic with the
/// overlay up, or a loop error / stdin close breaking out of the event loop —
/// can't strand the shell in the alt screen (scrollback invisible until
/// `reset`).
///
/// [`restore`]: InlineViewport::restore
static OVERLAY_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Chain a hook that leaves raw mode and shows the cursor before the default
/// panic handler runs, so a panic doesn't strand the terminal in raw mode. It
/// first leaves the alternate screen when the Ctrl+O overlay is up
/// ([`OVERLAY_ACTIVE`]), also turns focus reporting and bracketed paste back
/// off, and — when `keyboard_enhanced` (i.e. [`init`] pushed the flags) — pops
/// the keyboard-enhancement stack, so a panic can't leave the shell swapped to
/// the alt screen, with enhanced key reporting, focus reports, or paste
/// bracketing.
///
/// [`init`]: InlineViewport::init
fn install_panic_hook(keyboard_enhanced: bool) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Leave the alternate screen FIRST: the resets below assume the
        // primary screen (kitty keeps a separate keyboard-enhancement stack
        // per screen buffer, and `init` pushed onto the primary one), and the
        // panic message itself must land where the user can read it.
        if OVERLAY_ACTIVE.swap(false, Ordering::SeqCst) {
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
        }
        if keyboard_enhanced {
            let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        }
        #[cfg(unix)]
        let _ = execute!(io::stdout(), DisableFocusChange, DisableBracketedPaste);
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), Show);
        previous(info);
    }));
}

/// Environment escape hatch: set this to a truthy value to keep keyboard
/// enhancement **off** on terminals where the kitty protocol misbehaves (codex's
/// `CODEX_TUI_DISABLE_KEYBOARD_ENHANCEMENT`). See `docs/input/shift-enter.md`.
const DISABLE_KEYBOARD_ENHANCEMENT_ENV: &str = "ALTER_ZERO_DISABLE_KEYBOARD_ENHANCEMENT";

/// Environment override for [`margins_keep_scrollback`]: a falsy value scrolls
/// the whole screen for every committed line, for a terminal whose scrollback
/// is missing rows; a truthy one keeps the box still in Zellij too
/// (`docs/architecture/flicker.md`).
const SCROLL_MARGINS_ENV: &str = "ALTER_ZERO_SCROLL_MARGINS";

/// Whether the rows that scroll off the top inside margins reach this
/// terminal's scrollback, as far as its environment `var` says. They do
/// wherever the margins start at the screen's own first row — xterm's rule,
/// which terminals follow and codex writes its history by — except in Zellij,
/// which keeps only what the whole screen scrolls.
fn margins_keep_scrollback(var: impl Fn(&str) -> Option<String>) -> bool {
    let asked = var(SCROLL_MARGINS_ENV).map(|value| value.trim().to_ascii_lowercase());
    match asked.as_deref() {
        Some("0" | "false" | "no" | "off") => false,
        Some("1" | "true" | "yes" | "on") => true,
        _ => var("ZELLIJ").is_none(),
    }
}

/// Whether the terminal is at the other end of an ssh connection, by what
/// `var` says the login set: `SSH_CONNECTION`, `SSH_CLIENT` or `SSH_TTY`. One
/// that is set but empty names none.
#[must_use]
pub fn over_ssh(var: impl Fn(&str) -> Option<OsString>) -> bool {
    ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .into_iter()
        .any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// How long the startup read waits for the cursor report before giving up —
/// the budget crossterm's own `position()` had, which this read replaced.
#[cfg(unix)]
const STARTUP_REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// The terminal's input side, found the way crossterm finds it: stdin when
/// stdin is a tty, else the controlling terminal — the descriptor the loop's
/// `EventStream` goes on to read.
#[cfg(unix)]
enum TtyInput {
    Stdin(io::Stdin),
    Device(std::fs::File),
}

#[cfg(unix)]
impl TtyInput {
    fn open() -> io::Result<Self> {
        let stdin = io::stdin();
        if rustix::termios::isatty(&stdin) {
            Ok(Self::Stdin(stdin))
        } else {
            std::fs::File::options()
                .read(true)
                .write(true)
                .open("/dev/tty")
                .map(Self::Device)
        }
    }
}

#[cfg(unix)]
impl AsFd for TtyInput {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Self::Stdin(stdin) => stdin.as_fd(),
            Self::Device(file) => file.as_fd(),
        }
    }
}

/// Write the startup query and read the terminal's answer — the one stdin
/// read before the loop's `EventStream` exists (invariant 1), in raw mode.
/// `graphics` adds the kitty graphics query and `XTVERSION` ahead of the
/// cursor query, and `name` `XTVERSION` alone (`term::query`).
///
/// It reads **one byte at a time** so it stops on the cursor report's last
/// byte: whatever the user types after that is still unread, and the
/// `EventStream` gets it with crossterm's whole parser. What was typed
/// *before* it is in the answer's `typed`, for the loop to replay.
#[cfg(unix)]
fn startup_read(graphics: bool, name: bool) -> io::Result<query::StartupReplies> {
    let tty = TtyInput::open()?;
    // Raw mode's reads block until a byte arrives (VMIN 1, VTIME 0). Give
    // each read a tenth of a second instead, so the deadline is checked while
    // the terminal says nothing — POSIX's own read timeout, which holds on a
    // macOS tty where `poll` does not. `Now` applies it without discarding
    // the input already queued, which is the type-ahead.
    let raw = rustix::termios::tcgetattr(&tty)?;
    let mut timed = raw.clone();
    timed.special_codes[SpecialCodeIndex::VMIN] = 0;
    timed.special_codes[SpecialCodeIndex::VTIME] = 1;
    rustix::termios::tcsetattr(&tty, OptionalActions::Now, &timed)?;
    let replies = read_replies(&tty, graphics, name);
    // Back to raw mode's own reads however the read went.
    let restored = rustix::termios::tcsetattr(&tty, OptionalActions::Now, &raw);
    let replies = replies?;
    restored?;
    Ok(replies)
}

/// [`startup_read`]'s write and read loop.
#[cfg(unix)]
fn read_replies(tty: &TtyInput, graphics: bool, name: bool) -> io::Result<query::StartupReplies> {
    let mut stdout = io::stdout();
    stdout.write_all(query::startup_query(graphics, name).as_bytes())?;
    stdout.flush()?;
    let deadline = Instant::now() + STARTUP_REPLY_TIMEOUT;
    let mut scanner = query::ReplyScanner::new();
    let mut byte = [0u8; 1];
    while Instant::now() < deadline {
        match rustix::io::read(tty, &mut byte[..]) {
            // `0` is a tenth of a second with nothing (VTIME).
            Ok(1) if scanner.push(byte[0]) => break,
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(err) => return Err(err.into()),
        }
    }
    scanner.into_replies().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "The cursor position could not be read within a normal duration",
        )
    })
}

/// Whether keyboard enhancement should be left **off**, given the value of
/// [`DISABLE_KEYBOARD_ENHANCEMENT_ENV`]. A truthy value (`1`/`true`/`yes`,
/// case-insensitive, surrounding whitespace ignored) disables it; anything else —
/// including unset (`None`) — leaves it enabled. Pure, so it's unit-tested while
/// the surrounding terminal I/O is only smoke-covered.
fn keyboard_enhancement_disabled(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes")
    )
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::{Buffer, Cell};
    use ratatui::layout::{Position, Rect};
    use ratatui::style::Style;

    use super::{
        HEADLESS_SIZE, InlineViewport, OverlayPaint, SCROLL_MARGINS_ENV, changed_cells,
        keyboard_enhancement_disabled, margins_keep_scrollback, next_slice, overlay_paint,
        visible_cells,
    };

    /// A picture block's rows, `rows` of them, for placement `id` — the
    /// shape `ui::image_lines` reserves.
    fn block(id: u32, rows: u16) -> Vec<ratatui::text::Line<'static>> {
        (0..rows)
            .map(|row| {
                ratatui::text::Span::styled(
                    "  ",
                    Style::default().underline_color(crate::images::carrier(id, row)),
                )
                .into()
            })
            .collect()
    }

    /// The sizes `next_slice` cuts `lines` into, `per_slice` at a time.
    fn slice_sizes(lines: &[ratatui::text::Line<'static>], per_slice: usize) -> Vec<usize> {
        let mut rows = lines.iter().cloned().peekable();
        let mut left = lines.len();
        let mut sizes = Vec::new();
        while left > 0 {
            let slice = next_slice(&mut rows, left, per_slice);
            assert!(!slice.is_empty(), "rows ran out with {left} to go");
            left -= slice.len();
            sizes.push(slice.len());
        }
        sizes
    }

    #[test]
    fn a_commit_slice_never_ends_inside_a_picture() {
        // docs/performance/memory.md: a commit is written a slice at a time, its
        // pictures stamped per slice. A sixel piece is drawn in whole
        // six-pixel bands, so a block cut at a slice's edge loses a strip at
        // the cut for good — a slice that would end inside a block takes the
        // rest of it.
        use ratatui::text::Line;
        let text = |n: usize| (0..n).map(|i| Line::from(format!("row {i}")));
        let mut lines: Vec<Line<'static>> = text(3).collect(); // 0..3
        lines.extend(block(7, 6)); // 3..9
        lines.extend(text(2)); // 9..11
        lines.push(Line::default()); // 11: the spacer before a picture
        lines.extend(block(7, 4)); // 12..16: the same picture again
        lines.extend(text(5)); // 16..21
        assert_eq!(slice_sizes(&lines, 5), [9, 7, 5]);
        // A block that starts at a slice's edge is not pulled back, and the
        // same picture shown again after its spacer is a block of its own.
        assert_eq!(slice_sizes(&lines, 3), [3, 6, 3, 4, 3, 2]);
        // Two pictures back to back are two blocks.
        let mut pair = block(7, 3);
        pair.extend(block(8, 3));
        assert_eq!(slice_sizes(&pair, 2), [3, 3]);
        // A slice never takes more than it may: the rest of a block past
        // `left` waits for the next draw (a screenful's edge, which the
        // scroll between two draws cuts regardless).
        let mut rows = lines.clone().into_iter().peekable();
        assert_eq!(next_slice(&mut rows, 6, 5).len(), 6);
        assert_eq!(next_slice(&mut rows, 100, 1).len(), 3, "the block's rest");
    }

    #[test]
    fn a_headless_viewport_paints_nothing_and_keeps_nothing() {
        // docs/cli/headless.md: the session runs whole over it — every paint is
        // a no-op that succeeds, and a commit is dropped as it is queued, so
        // a long run never accumulates rows nobody will see.
        let mut term = InlineViewport::headless();
        assert!(term.is_headless());
        let (width, height) = HEADLESS_SIZE;
        assert_eq!(term.screen(), Rect::new(0, 0, width, height));
        term.insert_before(vec!["a committed row".into()]);
        assert!(
            term.pending.is_empty(),
            "nothing queued for a paint that never comes"
        );
        let app = crate::app::App::new();
        assert!(term.draw(5, |_, _| {}, &app).is_ok());
        assert!(term.reflow(vec!["row".into()], 5, |_, _| {}, &app).is_ok());
        assert!(term.enter_overlay().is_ok());
        assert!(term.draw_overlay(|_, _| {}).is_ok());
        assert!(term.exit_overlay().is_ok());
        assert!(term.restore().is_ok());
        assert!(term.take_typeahead().is_empty());
    }

    /// Where a [`captured`] viewport's bytes go.
    type Capture = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

    /// A viewport over a `width` × `height` screen that keeps every byte its
    /// paints write in the returned capture.
    fn captured(width: u16, height: u16) -> (InlineViewport, Capture) {
        let capture = Capture::default();
        let term = InlineViewport {
            backend: ratatui::backend::CrosstermBackend::new(super::Output::Captured(
                std::sync::Arc::clone(&capture),
            )),
            ..InlineViewport::offscreen(width, height)
        };
        (term, capture)
    }

    /// Everything written into `capture` since the last call.
    fn written(capture: &Capture) -> Vec<u8> {
        std::mem::take(&mut *capture.lock().expect("the capture's lock"))
    }

    #[cfg(unix)]
    #[test]
    fn focus_reports_stop_when_told_to_and_not_only_at_the_restore() {
        let (mut term, capture) = captured(80, 24);
        term.stop_focus_reports();
        assert_eq!(written(&capture), b"\x1b[?1004l");
    }

    #[test]
    fn an_escape_goes_out_whole_between_frames() {
        // herdr-core's status (docs/cli/herdr.md): the loop writes it after
        // every paint has flushed, as it is, with nothing else around it.
        let escape = "\x1b]7501;state=working:app=alter-zero\x1b\\";
        let (mut term, capture) = captured(40, 10);
        term.write_escape(escape).expect("written");
        assert_eq!(written(&capture), escape.as_bytes());
        // A headless run has no terminal to tell.
        let (mut term, capture) = captured(40, 10);
        term.headless = true;
        term.write_escape(escape).expect("nothing to write");
        assert!(written(&capture).is_empty());
    }

    #[test]
    fn a_link_over_several_rows_is_opened_on_each_of_them() {
        // docs/rendering/links.md: the inset between two rows of a wrapped URL
        // was blank already, so a frame that writes only what changed goes
        // from the last cell of one row straight to the first of the next.
        // One open would do for a terminal that marks each cell it prints;
        // Konsole keeps the link as the span from its open to its close.
        let (mut term, capture) = captured(20, 10);
        term.hyperlinks = true;
        let app = crate::app::App::new();
        term.draw(4, |_, _| {}, &app).unwrap();
        written(&capture);
        let url = "https://example.com/a/long/path";
        let style = crate::links::linked(Style::default(), url);
        let render = |area: Rect, buf: &mut Buffer| {
            let pieces = ["https://example", ".com/a/long/pa", "th"];
            for (y, piece) in (area.y..).zip(pieces) {
                buf.set_string(area.x + 2, y, piece, style);
            }
        };
        term.draw(4, render, &app).unwrap();
        let bytes = String::from_utf8(written(&capture)).unwrap();
        assert_eq!(bytes.matches(&format!(";{url}\x1b\\")).count(), 3);
        assert_eq!(bytes.matches(crate::links::OSC8_CLOSE).count(), 3);
    }

    #[test]
    fn a_resize_without_a_geometry_change_keeps_the_banner_repaintable() {
        let (mut term, _) = captured(80, 24);
        let banner = vec!["banner".into()];
        term.insert_before(banner.clone());
        term.anchor_above(banner);
        term.draw(5, |_, _| {}, &crate::app::App::new()).unwrap();
        assert!(term.has_anchor());
        assert!(!term.resized(80, 24));
        assert!(term.has_anchor(), "no rebuild will replace this anchor");
        assert!(term.resized(80, 25));
        assert!(!term.has_anchor());
    }

    #[test]
    fn closing_an_unpainted_overlay_never_switches_screens() {
        let (mut term, capture) = captured(0, 0);
        term.enter_overlay().unwrap();
        term.draw_overlay(|_, _| panic!("zero area")).unwrap();
        term.exit_overlay().unwrap();
        term.resized(80, 24);
        term.draw(5, |_, _| {}, &crate::app::App::new()).unwrap();

        let bytes = String::from_utf8(written(&capture)).unwrap();
        assert!(bytes.contains("\x1b[?2026h"));
        assert!(!bytes.contains("\x1b[?1049"));
    }

    #[test]
    fn resizing_under_an_overlay_switches_back_inside_the_rebuild() {
        let (mut term, capture) = captured(80, 24);
        let app = crate::app::App::new();
        term.enter_overlay().unwrap();
        term.draw_overlay(|_, _| {}).unwrap();
        written(&capture);
        term.resized(90, 30);
        term.exit_overlay().unwrap();
        term.reflow(vec!["history".into()], 5, |_, _| {}, &app)
            .unwrap();

        let bytes = String::from_utf8(written(&capture)).unwrap();
        let start = bytes.find("\x1b[?2026h").expect("begin update");
        let leave = bytes.find("\x1b[?1049l").expect("leave alternate screen");
        let history = bytes.find("history").expect("rewritten history");
        let end = bytes.find("\x1b[?2026l").expect("end update");
        assert!(start < leave && leave < history && history < end);
    }

    /// The cell a terminal shows for `cell`, in the emulator's terms: what
    /// it reads, its two colours and the attributes a row here can carry.
    fn shown_as(cell: &Cell) -> (String, vt100::Color, vt100::Color, bool, bool, bool) {
        let colour = |c: ratatui::style::Color| match c {
            ratatui::style::Color::Rgb(r, g, b) => vt100::Color::Rgb(r, g, b),
            ratatui::style::Color::Indexed(i) => vt100::Color::Idx(i),
            _ => vt100::Color::Default,
        };
        let m = cell.modifier;
        (
            cell.symbol().to_string(),
            colour(cell.fg),
            colour(cell.bg),
            m.contains(ratatui::style::Modifier::BOLD),
            m.contains(ratatui::style::Modifier::ITALIC),
            m.contains(ratatui::style::Modifier::UNDERLINED),
        )
    }

    #[test]
    fn a_commit_rendered_in_slices_reaches_the_terminal_cell_for_cell() {
        // docs/performance/memory.md: a commit is rendered a slice at a time through one
        // scratch buffer instead of as one buffer of every row. The terminal
        // must end up holding, in its scrollback and on screen, exactly what
        // the whole batch rendered at once would show — every symbol, colour
        // and attribute, wide glyphs and all — but for the text colour of a
        // blank, which shows nowhere (`cells::quiet_blanks`).
        use ratatui::style::{Color, Modifier};
        use ratatui::text::{Line, Span};
        use ratatui::widgets::{Paragraph, Widget};
        let (width, height) = (256, 20);
        assert!(
            super::commit_slice_rows(width) < height,
            "the fixture must cut every screenful into several slices"
        );
        let lines: Vec<Line<'static>> = (0..70u8)
            .map(|i| {
                let row = Line::from(vec![
                    Span::styled(
                        format!("{i:>3} "),
                        Style::default().fg(Color::Indexed(i % 16)),
                    ),
                    Span::styled(
                        format!("row {i} 日本語 text"),
                        Style::default()
                            .fg(Color::Rgb(i, 200 - i, 7))
                            .bg(Color::Rgb(10, 20, i))
                            .add_modifier(if i % 3 == 0 {
                                Modifier::BOLD
                            } else {
                                Modifier::ITALIC
                            }),
                    ),
                    Span::styled(" tail", Style::default().add_modifier(Modifier::UNDERLINED)),
                ]);
                if i % 5 == 0 { row.right_aligned() } else { row }
            })
            .collect();
        let area = Rect::new(0, 0, width, lines.len() as u16);
        let mut whole = Buffer::empty(area);
        Paragraph::new(lines.clone()).render(area, &mut whole);

        let app = crate::app::App::new();
        let (mut term, capture) = captured(width, height);
        term.insert_before(lines.clone());
        term.draw(1, |_, _| {}, &app).expect("the paint");
        let mut parser = vt100::Parser::new(height, width, 1_000);
        parser.process(&written(&capture));

        // The emulator's rows oldest first: its scrollback, then its screen.
        parser.screen_mut().set_scrollback(usize::MAX);
        let kept = parser.screen().scrollback();
        for (i, _) in lines.iter().enumerate() {
            let (offset, row) = if i < kept {
                (kept - i, 0)
            } else {
                (0, (i - kept) as u16)
            };
            parser.screen_mut().set_scrollback(offset);
            for x in 0..width {
                let cell = parser.screen().cell(row, x).expect("in the grid");
                if cell.is_wide_continuation() {
                    continue;
                }
                let got = (
                    cell.contents().to_string(),
                    cell.fgcolor(),
                    cell.bgcolor(),
                    cell.bold(),
                    cell.italic(),
                    cell.underline(),
                );
                let mut wanted = shown_as(&whole[(x, i as u16)]);
                if cell.contents() == " " && !cell.underline() {
                    wanted.1 = cell.fgcolor();
                }
                assert_eq!(got, wanted, "committed row {i}, column {x}");
            }
        }
    }

    #[test]
    fn a_line_is_written_whole_whatever_character_it_ends_on() {
        // A row that lands on a blank one is written as far as its last cell
        // that isn't blank, and the second cell of a wide character is blank.
        // The scrub that goes before an emoji like `⚠️` reached for that cell
        // all the same, so a reply with one at the end of a line closed the
        // app — as it was committed, and again whenever the screen was
        // rebuilt.
        let app = crate::app::App::new();
        for end in [
            "⚠\u{FE0F}",
            "❤\u{FE0F}",
            "1\u{FE0F}\u{20E3}",
            "❤\u{FE0F}\u{200D}🔥",
            "🔥",
            "你",
            "ｶ\u{FF9E}",
            "e\u{301}",
            "x",
        ] {
            let line = format!("careful {end}");
            // Ending on the window's last column, a column short of it, and
            // well inside.
            for width in [10, 11, 40] {
                let (mut term, capture) = captured(width, 10);
                let shows = |what: &str| {
                    let bytes = String::from_utf8(written(&capture)).expect("utf-8");
                    assert!(bytes.contains(end), "{end:?} at {width}, {what}: {bytes:?}");
                };
                term.insert_before(vec![line.clone().into()]);
                term.draw(3, region_reading("hello"), &app)
                    .expect("the commit");
                shows("committed");
                term.reflow(vec![line.clone().into()], 3, region_reading("hello"), &app)
                    .expect("the rebuild");
                shows("rebuilt");
            }
        }
    }

    /// A live region's render that writes `text` on its first row.
    fn region_reading(text: &'static str) -> impl FnOnce(Rect, &mut Buffer) {
        move |area, buf| {
            buf.set_string(area.x, area.y, text, Style::default());
        }
    }

    #[test]
    fn an_unchanged_inline_frame_writes_nothing() {
        // docs/performance/idle-cpu.md: the overlay's rule
        // (`an_unchanged_overlay_frame_writes_nothing`) for the inline region.
        // A frame is booked for every delta of a reply an agent streams in
        // the background, and most of those frames show exactly what the
        // screen holds (a token count that still rounds to the same `4.4k`)
        // — yet each one sent a synchronized update, a hidden cursor and a
        // move back to the seat it already had, dozens of times a second.
        let app = crate::app::App::new();
        let (mut term, capture) = captured(40, 10);
        term.draw(3, region_reading("hello"), &app)
            .expect("the first frame");
        assert!(
            !written(&capture).is_empty(),
            "the first frame paints the region"
        );
        term.draw(3, region_reading("hello"), &app)
            .expect("the same frame again");
        let bytes = written(&capture);
        assert!(
            bytes.is_empty(),
            "a frame the screen already shows is silence on the wire, got {:?}",
            String::from_utf8_lossy(&bytes)
        );
    }

    #[test]
    fn an_inline_frame_still_writes_whatever_changed() {
        // The silence is for a frame with nothing to say. A changed cell
        // goes out; so does the caret moving over cells that did not change
        // (an arrow key in the composer), a commit, and the banner's pose.
        let mut app = crate::app::App::new();
        let (mut term, capture) = captured(40, 10);
        let banner = vec!["banner".into()];
        term.insert_before(banner.clone());
        term.anchor_above(banner);
        term.draw(3, region_reading("hello"), &app)
            .expect("the first frame");
        written(&capture);

        term.draw(3, region_reading("hellO"), &app)
            .expect("a changed cell");
        let cell = String::from_utf8_lossy(&written(&capture)).into_owned();
        assert!(cell.contains('O'), "the changed cell goes out: {cell:?}");

        app.input.insert_str("ab");
        term.draw(3, region_reading("hellO"), &app)
            .expect("the caret moved");
        let (x, y) = crate::ui::cursor_position(term.view, &app);
        let caret = String::from_utf8_lossy(&written(&capture)).into_owned();
        assert!(
            caret.contains(&format!("\x1b[{};{}H", y + 1, x + 1)),
            "the caret's move goes out: {caret:?}"
        );

        term.pose_anchor(vec!["BANNER".into()]);
        term.draw(3, region_reading("hellO"), &app)
            .expect("the banner posed");
        let pose = String::from_utf8_lossy(&written(&capture)).into_owned();
        assert!(pose.contains("BANNER"), "the pose goes out: {pose:?}");

        term.insert_before(vec!["committed".into()]);
        term.draw(3, region_reading("hellO"), &app)
            .expect("a commit");
        let commit = String::from_utf8_lossy(&written(&capture)).into_owned();
        assert!(
            commit.contains("committed"),
            "the commit goes out: {commit:?}"
        );
    }

    #[test]
    fn the_return_from_an_overlay_is_written_though_its_cells_match() {
        // The return switches screens inside the next inline frame
        // (`resizing_under_an_overlay_switches_back_inside_the_rebuild`), so
        // that frame must be written even when every cell and the caret match
        // the frame before the overlay: skipping it would strand the terminal
        // on the alternate screen.
        let app = crate::app::App::new();
        let (mut term, capture) = captured(40, 10);
        term.draw(3, region_reading("hello"), &app)
            .expect("the inline frame");
        term.enter_overlay().expect("enter");
        term.draw_overlay(region_reading("overlay"))
            .expect("the overlay");
        written(&capture);
        term.exit_overlay().expect("exit");
        term.draw(3, region_reading("hello"), &app)
            .expect("the same inline frame");
        let bytes = String::from_utf8(written(&capture)).expect("utf-8");
        let start = bytes.find("\x1b[?2026h").expect("begin update");
        let leave = bytes.find("\x1b[?1049l").expect("leave alternate screen");
        let hello = bytes.find("hello").expect("the region, repainted");
        let end = bytes.find("\x1b[?2026l").expect("end update");
        assert!(start < leave && leave < hello && hello < end, "{bytes:?}");
    }

    /// Render `line` into a `width`-wide one-row buffer the way every full-cell
    /// paint does, then list what [`visible_cells`] would actually send to the
    /// backend, as `(column, symbol)` in emission order.
    fn drawn(line: &str, width: u16) -> Vec<(u16, String)> {
        let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
        buf.set_string(0, 0, line, Style::default());
        visible_cells(&buf.content, width as usize, Position::new(0, 0))
            .map(|(x, _, c)| (x, c.symbol().to_string()))
            .collect()
    }

    #[test]
    fn visible_cells_skips_the_cells_shadowed_by_a_wide_glyph() {
        // A wide glyph occupies one buffer cell plus a reset continuation cell
        // for the column it covers on screen. Emitting that continuation cell
        // prints a real space one column PAST the glyph (the terminal's cursor
        // already advanced two), drifting the rest of the row right — the bug
        // that misaligned and wrapped ("cut") table rows holding emoji. The
        // emitter must skip shadowed cells, exactly like `Buffer::diff`.
        assert_eq!(
            drawn("a🔥b", 6),
            vec![
                (0, "a".to_string()),
                (1, "🔥".to_string()),
                // column 2 is 🔥's shadow — the terminal covers it itself.
                (3, "b".to_string()),
                (4, " ".to_string()),
                (5, " ".to_string()),
            ]
        );
    }

    #[test]
    fn visible_cells_skips_the_shadow_of_every_wide_cluster_kind() {
        // CJK, a ZWJ family sequence, and a halfwidth-katakana dakuten pair all
        // occupy two columns per ratatui's `CellWidth` — the measure the buffer
        // used when it reset the continuation cell — so each shadows exactly the
        // one cell after it.
        for glyph in ["你", "👨\u{200D}👩\u{200D}👧\u{200D}👦", "ｶ\u{FF9E}"] {
            let out = drawn(&format!("{glyph}x"), 6);
            assert_eq!(out[0].1, glyph, "the cluster survives whole");
            assert_eq!(
                out[1],
                (2, "x".to_string()),
                "the next emitted cell sits AFTER the shadow: {glyph:?}"
            );
            assert!(
                !out.iter().any(|(x, _)| *x == 1),
                "the shadowed column is never emitted: {glyph:?}"
            );
        }
    }

    #[test]
    fn visible_cells_emits_every_cell_of_a_narrow_row() {
        // The common case is untouched: every cell of an all-ASCII row is sent,
        // in order, with no gaps for the backend to `MoveTo` across.
        assert_eq!(
            drawn("ab", 3),
            vec![
                (0, "a".to_string()),
                (1, "b".to_string()),
                (2, " ".to_string()),
            ]
        );
    }

    #[test]
    fn back_to_back_wide_glyphs_each_skip_one_shadow() {
        // Two adjacent emoji: columns 1 and 3 are shadows, so the run is drawn
        // at 0 and 2 — and the trailing pad keeps its own columns.
        assert_eq!(
            drawn("✅✅x", 6),
            vec![
                (0, "✅".to_string()),
                (2, "✅".to_string()),
                (4, "x".to_string()),
                (5, " ".to_string()),
            ]
        );
    }

    #[test]
    fn visible_cells_scrubs_then_redraws_a_vs16_shadow() {
        // Terminals disagree on VS16 emoji-presentation width, so the shadowed
        // cell can be left showing stale screen content on one that draws the
        // glyph narrow. For a VS16-bearing wide glyph the shadow is emitted
        // FIRST — scrubbing whatever the glyph won't cover — and the glyph
        // itself last, whole, over its own column. `Buffer::diff` carries the
        // same targeted workaround; every other wide cluster keeps the plain
        // skip (asserted above).
        assert_eq!(
            drawn("e⚠\u{FE0F}w", 6),
            vec![
                (0, "e".to_string()),
                (2, " ".to_string()),
                (1, "⚠\u{FE0F}".to_string()),
                (3, "w".to_string()),
                (4, " ".to_string()),
                (5, " ".to_string()),
            ],
            "the scrub space goes out before the glyph, the walk resumes after"
        );
    }

    #[test]
    fn visible_cells_shadow_stays_in_its_row_and_the_origin_offsets() {
        // A wide glyph ending row 0 must not swallow row 1's first cell, and
        // blit's area offset must land on every coordinate.
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 2));
        buf.set_string(0, 0, "ab🔥", Style::default());
        buf.set_string(0, 1, "cd", Style::default());
        let out: Vec<(u16, u16, &Cell)> =
            visible_cells(&buf.content, 4, Position::new(2, 5)).collect();
        let coords: Vec<(u16, u16)> = out.iter().map(|&(x, y, _)| (x, y)).collect();
        assert_eq!(
            coords,
            vec![(2, 5), (3, 5), (4, 5), (2, 6), (3, 6), (4, 6), (5, 6)],
            "row 0 drops only its shadowed column; row 1 emits in full"
        );
        assert_eq!(out[2].2.symbol(), "🔥");
        assert_eq!(
            out[3].2.symbol(),
            "c",
            "row 1 starts fresh — a shadow never crosses a row boundary"
        );
    }

    /// Two `width`-wide overlay frames from their row texts.
    fn frames(a: &[&str], b: &[&str], width: u16) -> (Buffer, Buffer) {
        let build = |rows: &[&str]| {
            let mut buf = Buffer::empty(Rect::new(0, 0, width, rows.len() as u16));
            for (y, row) in rows.iter().enumerate() {
                buf.set_string(0, y as u16, row, Style::default());
            }
            buf
        };
        (build(a), build(b))
    }

    #[test]
    fn an_unchanged_overlay_frame_writes_nothing() {
        // THE fix (docs/architecture/overlay-repaint.md): a terminal drops the user's mouse
        // selection the moment the cells under it are rewritten, and the
        // overlay used to re-serialize every cell of the screen up to 120
        // times a second while a turn streamed — so text in Ctrl+O / Ctrl+D
        // could not be copied until the turn ended. An identical frame must
        // now put NOTHING on the wire.
        let (prev, next) = frames(&["hello", "world"], &["hello", "world"], 5);
        assert!(matches!(
            overlay_paint(Some(&prev), &next),
            OverlayPaint::Unchanged
        ));
    }

    #[test]
    fn an_overlay_frame_emits_only_the_cells_that_changed() {
        // A streaming Ctrl+O tail-follows, so its live tail genuinely moves —
        // but the rows above it (where a reader has scrolled back and selected)
        // must stay untouched.
        let (prev, next) = frames(&["hello", "world"], &["hello", "WORLD"], 5);
        let OverlayPaint::Diff(updates) = overlay_paint(Some(&prev), &next) else {
            panic!("a changed frame diffs");
        };
        assert_eq!(updates.len(), 5, "only the second row's cells");
        assert!(
            updates.iter().all(|(_, y, _)| *y == 1),
            "row 0 is never rewritten, so a selection on it survives"
        );
    }

    #[test]
    fn the_first_overlay_frame_paints_in_full() {
        // `enter_overlay` requests a clear and drops the baseline: there is
        // nothing on the alternate screen to diff against.
        let (_, next) = frames(&[], &["hello"], 5);
        assert!(matches!(overlay_paint(None, &next), OverlayPaint::Full));
    }

    #[test]
    fn a_resized_overlay_paints_in_full() {
        // The emulator reflowed the alternate screen out from under the
        // baseline — and `Buffer::diff` needs matching areas anyway. (The
        // same-size case `resized` also has to answer is not visible here:
        // it drops the baseline itself, which lands on the `None` arm above.)
        let prev = Buffer::empty(Rect::new(0, 0, 5, 2));
        let next = Buffer::empty(Rect::new(0, 0, 8, 2));
        assert!(matches!(
            overlay_paint(Some(&prev), &next),
            OverlayPaint::Full
        ));
    }

    #[test]
    fn an_overlay_diff_skips_the_cells_shadowed_by_a_wide_glyph() {
        // The wide-glyph rule every full-cell paint owes (docs/rendering/table-streaming.md
        // *Wide glyphs*): emitting a shadow cell prints its space one column
        // past the glyph and drifts the rest of the row. `Buffer::diff` skips
        // them itself — this pins that the diff path inherits it.
        let (prev, next) = frames(&["ab"], &["\u{1f525}b"], 3);
        let OverlayPaint::Diff(updates) = overlay_paint(Some(&prev), &next) else {
            panic!("a changed frame diffs");
        };
        assert!(
            !updates.iter().any(|(x, _, _)| *x == 1),
            "the shadowed column is never emitted: {updates:?}"
        );
    }

    /// What [`changed_cells`] writes to turn `prev` into `next`, one row each,
    /// as `(column, symbol)` in the order it goes out.
    fn rewritten(prev: &str, next: &str, width: u16) -> Vec<(u16, String)> {
        let (prev, next) = frames(&[prev], &[next], width);
        changed_cells(&prev, &next)
            .into_iter()
            .map(|(x, _, cell)| (x, cell.symbol().to_string()))
            .collect()
    }

    #[test]
    fn an_emoji_sequence_is_drawn_after_the_blank_behind_it() {
        // `Buffer::diff` sends `⚠️` and then the blank its second cell became.
        // A terminal that draws the emoji two columns wide takes a write to
        // either of them as the end of it, so an emoji that landed on text
        // was gone from the screen the moment it was drawn. The full paint
        // sends the blank first (`visible_cells_scrubs_then_redraws_a_vs16_shadow`).
        assert_eq!(
            rewritten("abcde", "a⚠\u{FE0F}de", 5),
            drawn("a⚠\u{FE0F}de", 5)
        );
    }

    #[test]
    fn the_column_after_an_emoji_sequence_is_written_though_it_did_not_change() {
        // tmux 3.4 marks the column *after* the two `⚠️` takes as the
        // emoji's own. Left at that, what stood there is hidden, and the next
        // border drawn over the row gets a hole where the emoji was. Writing
        // the column again is what puts it right.
        let columns: Vec<u16> = rewritten("a⚠ de", "a⚠\u{FE0F}de", 5)
            .into_iter()
            .map(|(x, _)| x)
            .collect();
        assert!(columns.contains(&3), "{columns:?}");
    }

    #[test]
    fn a_character_made_of_several_leaves_nothing_behind() {
        // Its second cell is blank in the buffer, and so is what follows once
        // it is gone: nothing there to write, by the buffers. On the screen
        // that column may hold a part of it, as tmux 3.4 puts the frame of
        // `1️⃣` there and the second half of `ｶﾞ`.
        for glyph in ["1\u{FE0F}\u{20E3}", "⚠\u{FE0F}", "🇵🇭", "ｶ\u{FF9E}"] {
            assert_eq!(rewritten(glyph, "a", 4), drawn("a", 4), "{glyph:?}");
        }
    }

    #[test]
    fn only_a_changed_row_is_written_whole_for_the_emoji_on_it() {
        // A row that didn't change is left alone whatever it holds, so a
        // selection over it survives, and a row of plain text, or of
        // characters every terminal draws alike, is still sent by the cell.
        let (prev, next) = frames(
            &["⚠\u{FE0F} ok", "你 one", "e\u{301} one"],
            &["⚠\u{FE0F} ok", "你 onE", "e\u{301} onE"],
            6,
        );
        let cells: Vec<(u16, u16)> = changed_cells(&prev, &next)
            .into_iter()
            .map(|(x, y, _)| (x, y))
            .collect();
        assert_eq!(cells, [(5, 1), (4, 2)]);
    }

    #[test]
    fn both_screens_draw_an_emoji_sequence_after_the_blank_behind_it() {
        // The two paints that send only what changed: the live region's and
        // the overlays'.
        let app = crate::app::App::new();
        let drawn = "a\x1b[1;3H \x1b[1;2H⚠\u{FE0F}\x1b[1;4Hde";
        let (mut term, capture) = captured(5, 10);
        for text in ["abcde", "a⚠\u{FE0F}de"] {
            written(&capture);
            term.draw(3, region_reading(text), &app)
                .expect("an inline frame");
        }
        let bytes = String::from_utf8(written(&capture)).expect("utf-8");
        assert!(bytes.contains(drawn), "the live region: {bytes:?}");

        let (mut term, capture) = captured(5, 10);
        term.enter_overlay().expect("enter");
        for text in ["abcde", "a⚠\u{FE0F}de"] {
            written(&capture);
            term.draw_overlay(region_reading(text))
                .expect("an overlay frame");
        }
        let bytes = String::from_utf8(written(&capture)).expect("utf-8");
        assert!(bytes.contains(drawn), "the overlay: {bytes:?}");
    }

    #[test]
    fn keyboard_enhancement_is_on_by_default() {
        // Unset (or an unrecognised value) keeps enhancement enabled.
        assert!(!keyboard_enhancement_disabled(None));
        assert!(!keyboard_enhancement_disabled(Some("")));
        assert!(!keyboard_enhancement_disabled(Some("0")));
        assert!(!keyboard_enhancement_disabled(Some("false")));
        assert!(!keyboard_enhancement_disabled(Some("nope")));
    }

    #[test]
    fn rows_scroll_inside_margins_unless_the_terminal_would_lose_them() {
        // docs/architecture/flicker.md: Zellij keeps only what the whole
        // screen scrolls. `ZELLIJ` is `0` in its first session, so any value
        // is one.
        let env = |vars: &'static [(&'static str, &'static str)]| {
            margins_keep_scrollback(|name| {
                let var = vars.iter().find(|(var, _)| *var == name);
                var.map(|(_, value)| (*value).to_string())
            })
        };
        assert!(env(&[]));
        assert!(env(&[("TMUX", "/tmp/tmux-1/default,1,0")]));
        assert!(!env(&[("ZELLIJ", "0")]));
        // The override says so either way; anything else is no answer.
        for off in ["0", "false", " No ", "OFF"] {
            assert!(!env(match off {
                "0" => &[(SCROLL_MARGINS_ENV, "0")],
                "false" => &[(SCROLL_MARGINS_ENV, "false")],
                " No " => &[(SCROLL_MARGINS_ENV, " No ")],
                _ => &[(SCROLL_MARGINS_ENV, "OFF")],
            }));
        }
        assert!(env(&[("ZELLIJ", "0"), (SCROLL_MARGINS_ENV, "1")]));
        assert!(!env(&[("ZELLIJ", "0"), (SCROLL_MARGINS_ENV, "")]));
    }

    #[test]
    fn truthy_env_values_disable_keyboard_enhancement() {
        assert!(keyboard_enhancement_disabled(Some("1")));
        assert!(keyboard_enhancement_disabled(Some("true")));
        assert!(keyboard_enhancement_disabled(Some("TRUE")));
        assert!(keyboard_enhancement_disabled(Some("yes")));
        assert!(keyboard_enhancement_disabled(Some("  Yes  ")));
    }

    #[test]
    fn settling_a_preview_does_not_repaint_the_untouched_composer() {
        // A fast reply replaces the top of the strip with its final text
        // and spacer. Everything below stays on the same terminal rows.
        let app = crate::app::App::new();
        let (mut term, capture) = captured(80, 8);
        let mut parser = vt100::Parser::new(8, 80, 0);
        term.draw(
            8,
            |area, buf| {
                buf.set_string(0, area.y, "Working", Style::default());
                buf.set_string(0, area.y + 2, "Status 1", Style::default());
                buf.set_string(0, area.y + 5, "Draft 界", Style::default());
            },
            &app,
        )
        .unwrap();
        parser.process(&written(&capture));
        term.set_view_height(6);
        term.insert_before(vec!["Ready".into(), Default::default()]);
        term.draw(
            6,
            |area, buf| {
                buf.set_string(0, area.y, "Status 2", Style::default());
                buf.set_string(0, area.y + 3, "Draft 界", Style::default());
            },
            &app,
        )
        .unwrap();
        let frame = written(&capture);
        parser.process(&frame);
        let contents = parser.screen().contents();
        let rows: Vec<_> = contents.lines().map(str::trim_end).collect();
        assert_eq!(rows, ["Ready", "", "Status 2", "", "", "Draft 界", "", ""]);
        assert!(
            !String::from_utf8_lossy(&frame).contains("Draft"),
            "an unchanged draft was sent to the terminal again"
        );
    }
}
