//! Clipboard I/O — the boundary for Ctrl+V image paste (read) and `/copy`
//! (write).
//!
//! The **read** side is a focused port of codex's `clipboard_paste.rs`: pull an
//! image off the system clipboard (raw bytes, or a copied image *file*) and
//! save it into the session's **paste folder** —
//! `{config_home}/image-cache/{session}/{N}.{ext}` ([`paste_store_dir`]),
//! numbered in paste order — whose path the backend reads (the TUI never
//! base64-encodes it — codex parity) and the model is **told**
//! (`paste::annotate_image_placeholders` turns the message's `[Image #N]`
//! into `[Image #N: {path}]`), so it can `read` the picture again or hand the
//! path to a tool. A file already in an accepted format is **copied
//! verbatim** (no decode/re-encode — the fast path), and so — on Linux — is a
//! screenshot: the owner offers it as `image/png`, and the `linux` half
//! streams those bytes into the folder — before arboard is even constructed
//! — instead of letting arboard decode them to RGBA for us to encode straight
//! back, a round trip that cost ~24 MB of transient memory per paste and left
//! a residue behind (`docs/performance/memory.md`); the stream is capped at
//! [`CLIPBOARD_IMAGE_MAX_BYTES`] so an owner can't fill the disk. Anything
//! else is transcoded to PNG, encoded straight into the file rather than
//! through a growing in-memory buffer. Every path **stages** its bytes in a
//! hidden file inside the folder and takes the next free number only once
//! the picture is whole and its header parses (`store_image` →
//! `keep_numbered`), so a refused paste leaves nothing behind, a paste never
//! overwrites another, and two pastes in flight can't claim one name. The
//! event loop calls this on a **background thread**
//! (`tui::workers::spawn_image_paste`): a large screenshot's PNG encode takes
//! real time, and running it on the loop would freeze the status animations.
//! The **write** side ([`copy_to_clipboard`], the `copy` submodule) is
//! `/copy`'s path. It sets the native clipboard via arboard and reaches the
//! user's terminal: through tmux's own buffer inside tmux, and with an OSC
//! 52 escape elsewhere. The terminal half always runs inside a multiplexer
//! and over SSH, and is the fallback on a desktop. See `docs/slash-commands/copy.md`.
//!
//! The clipboard/terminal **I/O** here carries no unit tests (like `term.rs`);
//! the happy paths need a real clipboard server, so they're exercised under
//! Xvfb (`tests/clipboard_linux.rs`) and by hand, and `scripts/smoke.sh`
//! covers the no-clipboard paths: the image read's graceful error, and
//! `/copy` reaching tmux's buffer and the terminal behind a remote tmux. The
//! **filesystem** half (the staging, the numbering, the verbatim copy, the
//! streamed encode) and the pure helpers *are* unit-tested. So are the image
//! attach/placeholder logic in `App` ([`crate::app::App::attach_image`]), the
//! `base64` encoding below, and the copy's routing and escape framing (like
//! `frame`'s rate-limit math).

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

mod copy;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
mod macos;

pub use copy::{ClipboardLease, copy_to_clipboard};

/// The most bytes a clipboard image may stream into its file before the
/// paste is refused — a bound on the *file*, since the streaming paths never
/// hold the picture in memory (the `SHELL_OUTPUT_MAX_BYTES` posture: an owner
/// that streams forever must not fill the disk). Public so the memory gate
/// (`tests/image_paste_memory.rs`) can name what it drives against.
pub const CLIPBOARD_IMAGE_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// The buffer the streaming paths move bytes through — with the odd property
/// slice or pipe read, the whole of what a streamed paste costs in memory.
const STREAM_BUF_BYTES: usize = 64 * 1024;

/// The prefix of a paste's hidden **staging** file inside its folder,
/// `.alter-zero-paste-{random}.{ext}`: the dot keeps a half-written picture
/// out of a directory listing, and the non-numeric stem keeps it out of
/// [`next_image_number`]'s count.
const STAGING_PREFIX: &str = ".alter-zero-paste-";

/// How many taken numbers a paste steps past before giving up — a bound on
/// the loop, not a limit anyone reaches: the scan starts at the first free
/// number, and only a paste racing this one can take it first.
const NUMBER_RETRIES: u32 = 64;

/// Where a session's pastes are saved: `{config_home}/image-cache/{session}`
/// — under the config home rather than the temp dir, so a picture pasted
/// today is still there tomorrow, for the model to `read` and for a `/resume`
/// to draw (`docs/input/image-paste.md`). Pure: the folder itself is created on
/// the first paste ([`read_clipboard_image`]), so a session that never
/// pastes never makes one.
#[must_use]
pub fn paste_store_dir(config_home: &Path, session: &str) -> PathBuf {
    config_home.join("image-cache").join(session)
}

/// The number the next paste takes in a folder holding `names`: one past the
/// highest numbered name (`1.png`, `2.jpg` → `3`), `1` in an empty folder.
/// Only a name whose stem is a number counts — a deleted paste leaves a gap
/// rather than a reused number, and the folder's other files (an in-flight
/// staging copy, a stray note) can't shift the count. Pure.
#[must_use]
pub fn next_image_number<'a>(names: impl IntoIterator<Item = &'a str>) -> u32 {
    names
        .into_iter()
        .filter_map(|name| {
            let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
            stem.parse::<u32>().ok()
        })
        .max()
        .map_or(1, |highest| highest.saturating_add(1))
}

/// How many bytes of pasted pictures are kept under
/// `{config_home}/image-cache` before the oldest sessions' folders are
/// swept. A **size** bound rather than an age one: a rollout is kept
/// indefinitely, so a conversation stays resumable for as long as the user
/// has it, and dropping its pictures after N days would break one that is
/// still perfectly good while there is disk to spare. Here nothing is
/// deleted until the store actually gets big, and then only the oldest.
/// `ALTER_ZERO_IMAGE_CACHE_MAX_BYTES` overrides it, `0` meaning no limit
/// (the `ALTER_ZERO_CHECKPOINT_MAX_BYTES` convention).
pub const IMAGE_CACHE_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// Which session folders under the image cache to delete so the store fits
/// `cap` bytes, in the order they go — never `keep`, the live session's own.
///
/// Empty folders go first and unconditionally: one is what a paste that
/// failed after creating its directory leaves behind, and deleting it loses
/// nothing. Past that the **oldest** folders go, one at a time, only until
/// the total fits — so a big store costs the conversations nobody has
/// touched in longest, and a store inside the cap costs nothing at all.
/// `cap` of `0` is no limit. Pure: the boundary lists the directory, sums
/// each folder, and removes what this names (`tui::config::sweep_image_cache`).
#[must_use]
pub fn evictable_paste_dirs(
    entries: &[(PathBuf, u64, std::time::SystemTime)],
    cap: u64,
    keep: &Path,
) -> Vec<PathBuf> {
    let mut candidates: Vec<&(PathBuf, u64, std::time::SystemTime)> =
        entries.iter().filter(|(dir, ..)| dir != keep).collect();
    // Oldest first — the sweep's whole order, and the empty ones read off
    // the front of it below.
    candidates.sort_by_key(|(_, _, modified)| *modified);
    let mut out: Vec<PathBuf> = Vec::new();
    let mut total: u64 = entries.iter().map(|(_, bytes, _)| *bytes).sum();
    for (dir, bytes, _) in &candidates {
        if *bytes == 0 {
            out.push(dir.clone());
        }
    }
    if cap == 0 {
        return out;
    }
    for (dir, bytes, _) in candidates {
        if total <= cap {
            break;
        }
        if *bytes == 0 {
            continue; // already swept, and it frees nothing anyway
        }
        total = total.saturating_sub(*bytes);
        out.push(dir.clone());
    }
    out
}

/// Why a streamed clipboard image produced no file.
#[derive(Debug)]
pub(crate) enum StreamError {
    /// The stream passed [`CLIPBOARD_IMAGE_MAX_BYTES`]. Terminal: the paste is
    /// refused outright rather than handed to a path that would *decode* the
    /// very picture the cap exists to keep out of memory.
    TooLarge(String),
    /// Anything else — a server that couldn't be reached, an owner that
    /// stalled, a header that didn't parse. The caller may fall through.
    Failed(String),
}

impl StreamError {
    fn into_message(self) -> String {
        match self {
            Self::TooLarge(message) | Self::Failed(message) => message,
        }
    }
}

/// A writer that refuses to pass `max` bytes — `InvalidData` the moment a
/// stream would exceed it — so a runaway or lying clipboard owner is cut off
/// rather than filling the disk. Pure over the inner writer, so it is
/// unit-tested with a cap of a kilobyte.
pub(crate) struct CappedWriter<W: Write> {
    inner: W,
    written: u64,
    max: u64,
    exceeded: bool,
}

impl<W: Write> CappedWriter<W> {
    pub(crate) fn new(inner: W, max: u64) -> Self {
        Self {
            inner,
            written: 0,
            max,
            exceeded: false,
        }
    }

    /// Whether a write was refused for passing the cap.
    pub(crate) fn exceeded(&self) -> bool {
        self.exceeded
    }

    #[cfg(test)]
    pub(crate) fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: Write> Write for CappedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let room = self.max.saturating_sub(self.written);
        if u64::try_from(buf.len()).unwrap_or(u64::MAX) > room {
            self.exceeded = true;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the image exceeds {} bytes", self.max),
            ));
        }
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// How the red notice of a picture that would not paste opens; the reason
/// follows. Ctrl+V works while a turn runs, so a red line that opens on this
/// is no turn's end (`crate::recap`).
pub const PASTE_FAILED: &str = "Failed to paste image:";

/// Read an image from the system clipboard and save it into the paste folder
/// `dir` — `{config_home}/image-cache/{session}`, [`paste_store_dir`],
/// created here on first use — as the folder's next number, `{N}.{ext}`,
/// returning that path (kept on disk for the backend to read by path and for
/// the model to be told). **Blocking** — the loop runs it on a worker thread
/// (`tui::workers::spawn_image_paste`), never inline.
///
/// On any failure — no clipboard server (headless / unsupported), nothing
/// image-shaped on the clipboard, or an encode/write error — returns a short
/// human-readable message for the red `Failed to paste image: {msg}` notice the
/// loop commits ([`PASTE_FAILED`], codex's `new_error_event`), and leaves
/// nothing in the folder.
/// On Linux a session naming **no display at all** is refused first, before
/// anything is probed (`require_display`): that is every container and SSH
/// login, where the old answer was whatever arboard's X11 probe ran into.
///
/// Mirrors codex: prefer an image *file* on the clipboard (e.g. one copied in
/// a GUI file manager) — copied verbatim when it is already in an accepted
/// format, transcoded to PNG otherwise (`image_from_files`) — preceded, on
/// Linux, by the owner's own encoded bytes streamed to disk (`linux` —
/// `image/png` first, then `jpeg`/`gif`/`webp`), and followed by the raw
/// RGBA image bytes (e.g. a screenshot on macOS or Windows, where the OS
/// hands over pixels), which are PNG-encoded.
pub fn read_clipboard_image(dir: &Path) -> Result<PathBuf, String> {
    // A session that names no display has no clipboard to reach — a
    // container entered with `docker exec -it`, an SSH login: the terminal
    // carries keystrokes, never the desktop's selection. Say so at once, and
    // what works instead, rather than let arboard go looking for an X server
    // and report whatever that probe ran into (`docs/distribution/docker.md`).
    #[cfg(target_os = "linux")]
    require_display(
        std::env::var_os("DISPLAY").as_deref(),
        std::env::var_os("WAYLAND_DISPLAY").as_deref(),
    )?;

    // macOS has no `DISPLAY`; its gate is the window server. A daemon or an
    // `ssh` login never entered one, and `NSPasteboard` answers NULL there —
    // so ask first, for the same reason Linux does: the refusal can then say
    // what is wrong instead of reporting whatever the backend ran into
    // (`macos::require_gui_session`).
    #[cfg(target_os = "macos")]
    macos::require_gui_session()?;

    // Linux first, and before arboard is so much as constructed (each
    // construction is an X11 connection and a serving thread, torn down again
    // at the end): the owner offers a screenshot as `image/png` already — the
    // one target arboard would ask it for — so take the bytes as bytes,
    // streamed into the folder, instead of having them decoded to RGBA only
    // to encode them back (`linux`). Nothing found, or a read that failed,
    // falls through to arboard's own path, so the worst case is unchanged; a
    // stream past the byte cap is the one refusal that does not fall through.
    #[cfg(target_os = "linux")]
    match linux::stream_image_into(dir) {
        Ok(Some(path)) => return Ok(path),
        Err(StreamError::TooLarge(reason)) => return Err(reason),
        Ok(None) | Err(StreamError::Failed(_)) => {}
    }

    let mut clipboard = arboard::Clipboard::new().map_err(clipboard_unavailable)?;

    // An image *file* on the clipboard (codex's `file_list()` path — one copied
    // in a GUI file manager) is handled without a full decode where possible.
    if let Ok(files) = clipboard.get().file_list()
        && let Some(result) = image_from_files(dir, &files)
    {
        return result;
    }

    // Raw image bytes (e.g. a screenshot) — rebuild and PNG-encode.
    match clipboard_raw_image(&mut clipboard) {
        Some(image) => encode_png_into(dir, &image),
        // macOS: arboard's read refuses the pasteboard's default picture shape
        // (a 16-bit floating-point TIFF, what a ⌃⇧⌘4 screenshot plants), so
        // before telling the user there is no image, ask AppKit to hand the
        // same picture over as PNG (`macos`). `Ok(None)` means the pasteboard
        // really held none.
        #[cfg(target_os = "macos")]
        None => match macos::coerce_into(dir) {
            Ok(Some(path)) => Ok(path),
            Ok(None) => Err(NO_IMAGE_ON_CLIPBOARD.to_string()),
            Err(StreamError::TooLarge(reason) | StreamError::Failed(reason)) => Err(reason),
        },
        #[cfg(not(target_os = "macos"))]
        None => Err(NO_IMAGE_ON_CLIPBOARD.to_string()),
    }
}

/// What a paste says when the clipboard genuinely holds no picture — a text or
/// file copy, an empty clipboard. It names what was *tried* so the answer is
/// actionable: the two shapes that look like an image and are not (a file, a
/// web page's `public.html`) are called out, and the escape hatch is the same
/// one a display-less Linux session gets — put the picture on disk and ask for
/// its path (`docs/input/image-paste.md`).
pub const NO_IMAGE_ON_CLIPBOARD: &str = "no image on the clipboard — copy a picture itself \
     (not a file, and not a web page's selection), or save it and ask Alter Zero to read its \
     path";

/// Why a Linux paste is refused in a session that names no display, and what
/// to do instead. It names both variables because the fix is to forward one
/// (`docs/distribution/docker.md` *The clipboard*), and it speaks for **this** agent
/// ([`crate::APP_NAME`], pinned by a test).
#[cfg(target_os = "linux")]
const NO_DISPLAY_REASON: &str = "no desktop clipboard in this session (neither DISPLAY nor \
     WAYLAND_DISPLAY is set). Save the image file where this session can reach it, then ask \
     Alter Zero to read its path.";

/// What a Linux paste adds when a display *is* named but cannot be reached —
/// a forwarded socket that went stale, an X server refusing the cookie.
#[cfg(target_os = "linux")]
const UNREACHABLE_HINT: &str = ". Check this session's display connection, or save the image \
     file where this session can reach it and ask Alter Zero to read its path.";

/// Whether this session names a display server at all. Pure over the two
/// values [`read_clipboard_image`] reads, so the rule is tested without
/// touching the process environment: a variable that is set but empty names
/// nothing, and one this process cannot read as UTF-8 is still a display —
/// the backend's to accept or refuse. It connects to nothing and guesses at
/// no socket path: a configured display is left to its own backend.
#[cfg(target_os = "linux")]
fn require_display(
    display: Option<&std::ffi::OsStr>,
    wayland: Option<&std::ffi::OsStr>,
) -> Result<(), String> {
    let names = |value: Option<&std::ffi::OsStr>| value.is_some_and(|v| !v.is_empty());
    if names(display) || names(wayland) {
        Ok(())
    } else {
        Err(NO_DISPLAY_REASON.to_string())
    }
}

/// The message for a clipboard that could not be opened: the backend's own
/// cause, kept whole, and on Linux the way around it.
fn clipboard_unavailable(error: impl std::fmt::Display) -> String {
    let reason = format!("clipboard unavailable: {error}");
    #[cfg(target_os = "linux")]
    let reason = reason + UNREACHABLE_HINT;
    reason
}

/// Stream an **already-encoded** image — the clipboard's own `image/png`
/// bytes — into the paste folder `dir` under the next number with extension
/// `ext`, verbatim: no decode, no re-encode, and never more than a buffer's
/// worth of it in memory at once. The header must parse as a picture once
/// written (`image::image_dimensions` reads only the header), so a source
/// that lied is refused with its staging file removed; a stream past
/// [`CLIPBOARD_IMAGE_MAX_BYTES`] is refused the same way. Public for the
/// memory gate, which has no clipboard to stream from.
pub fn stream_encoded_image_into(
    dir: &Path,
    reader: &mut impl Read,
    ext: &str,
) -> Result<PathBuf, String> {
    stream_encoded_image_into_capped(dir, reader, ext, CLIPBOARD_IMAGE_MAX_BYTES)
}

/// [`stream_encoded_image_into`] with the byte cap spelled out — the testable
/// half, so a refused stream can be shown to leave nothing behind without
/// writing a quarter of a gigabyte to prove it.
fn stream_encoded_image_into_capped(
    dir: &Path,
    reader: &mut impl Read,
    ext: &str,
    max: u64,
) -> Result<PathBuf, String> {
    match store_image(dir, ext, max, |out| {
        io::copy(reader, out)
            .map(Some)
            .map_err(|e| format!("could not stream the image: {e}"))
    }) {
        Ok(Some(path)) => Ok(path),
        Ok(None) => Err("the clipboard image was empty".to_string()),
        Err(error) => Err(error.into_message()),
    }
}

/// Store one encoded image in the paste folder `dir` under its next number
/// with extension `ext`.
///
/// `fill` writes the bytes to the writer it is handed — through a buffer and
/// under the byte cap — answering `Ok(None)` when the source turned out to
/// hold nothing (the staging file is then discarded and `Ok(None)` returned).
/// The header is parsed before the file takes its number, so an owner that
/// lied about its target is refused with its staging file removed. Shared by
/// the Linux clipboard reads, the verbatim file copy and the reader-based
/// [`stream_encoded_image_into`].
pub(crate) fn store_image(
    dir: &Path,
    ext: &str,
    max: u64,
    fill: impl FnOnce(&mut dyn Write) -> Result<Option<u64>, String>,
) -> Result<Option<PathBuf>, StreamError> {
    let tmp = staging_file(dir, ext).map_err(StreamError::Failed)?;
    {
        let mut out = CappedWriter::new(
            io::BufWriter::with_capacity(STREAM_BUF_BYTES, tmp.as_file()),
            max,
        );
        match fill(&mut out) {
            Ok(Some(_)) => {}
            // Every early return drops `tmp`, which deletes the staging file.
            Ok(None) => return Ok(None),
            Err(reason) if out.exceeded() => return Err(StreamError::TooLarge(reason)),
            Err(reason) => return Err(StreamError::Failed(reason)),
        }
        out.flush()
            .map_err(|e| StreamError::Failed(format!("could not write the image: {e}")))?;
    }
    image::image_dimensions(tmp.path())
        .map_err(|e| StreamError::Failed(format!("the clipboard image did not parse: {e}")))?;
    keep_numbered(tmp, dir, ext)
        .map(Some)
        .map_err(StreamError::Failed)
}

/// A hidden staging file **inside** `dir` — created along with the folder if
/// need be — for a picture on its way in ([`STAGING_PREFIX`]): inside, so the
/// move onto its number is a same-filesystem rename. Dropped unkept it
/// deletes itself, which is every refusal's cleanup.
pub(crate) fn staging_file(dir: &Path, ext: &str) -> Result<tempfile::NamedTempFile, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .suffix(&format!(".{ext}"))
        .tempfile_in(dir)
        .map_err(|e| format!("could not create a file in {}: {e}", dir.display()))
}

/// Move a finished staging file onto the folder's next free number,
/// `{N}.{ext}` ([`next_image_number`] over the folder's names), and return
/// that path. The number is **reserved** with an exclusive create before the
/// move: two paste workers scanning the same folder can pick the same next
/// number, an exclusive create can't be won twice, and the loser simply
/// takes the one after — so no paste is ever overwritten by another, and a
/// picture already in the folder is never clobbered either.
pub(crate) fn keep_numbered(
    tmp: tempfile::NamedTempFile,
    dir: &Path,
    ext: &str,
) -> Result<PathBuf, String> {
    let names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("could not list {}: {e}", dir.display()))?
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    let mut number = next_image_number(names.iter().map(String::as_str));
    for _ in 0..NUMBER_RETRIES {
        let target = dir.join(format!("{number}.{ext}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(reserved) => {
                // Windows cannot replace the destination while it is open.
                // The file itself still reserves the number after close.
                drop(reserved);
                return match tmp.persist(&target) {
                    Ok(_file) => Ok(target),
                    Err(error) => {
                        // `error.file` is the staging file, dropped — and so
                        // deleted — with the error; the reservation goes too.
                        let _ = std::fs::remove_file(&target);
                        Err(format!("could not save the image: {}", error.error))
                    }
                };
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(format!("could not name the image: {error}")),
        }
    }
    Err(format!(
        "could not find a free number for the image in {}",
        dir.display()
    ))
}

/// Give the pasted picture at `picture` a file of its own in the paste folder
/// `dir`, under the folder's next number, and return that path — what a fork
/// does with each picture of the conversation it copies
/// (`docs/sessions/session-lock.md`). Each conversation deletes the pictures
/// its rewinds and edits let go of (`docs/input/image-paste.md`), so a file
/// the two shared would let either one take the other's.
///
/// A **hard link** where the filesystem allows one: no byte is copied, and
/// removing either name leaves the other whole. A link is never made over a
/// name that exists, so two takers of one number can't both win it, as with
/// `keep_numbered`'s exclusive create. Where no link can be made, a verbatim
/// copy (`copy_file_into`). A picture already gone is an `Err`, with no
/// folder made for it.
///
/// # Errors
///
/// When `picture` is no file, or neither a link nor a copy can be made.
pub fn own_image(dir: &Path, picture: &Path) -> Result<PathBuf, String> {
    if !picture.is_file() {
        return Err(format!("{} is not there", picture.display()));
    }
    let ext = picture
        .extension()
        .and_then(|ext| ext.to_str())
        .map_or_else(|| "png".to_string(), str::to_ascii_lowercase);
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    link_numbered(dir, picture, &ext).or_else(|_| copy_file_into(dir, picture, &ext))
}

/// Hard-link `picture` into `dir` as `{N}.{ext}` under the folder's next free
/// number ([`next_image_number`]), stepping past a number a paste in flight
/// took first.
fn link_numbered(dir: &Path, picture: &Path, ext: &str) -> io::Result<PathBuf> {
    let names: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    let mut number = next_image_number(names.iter().map(String::as_str));
    for _ in 0..NUMBER_RETRIES {
        let target = dir.join(format!("{number}.{ext}"));
        match std::fs::hard_link(picture, &target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free number for the picture",
    ))
}

/// The eight bytes every PNG opens with.
#[cfg(any(target_os = "macos", test))]
const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

/// The chunks [`strip_png_metadata`] keeps: the four critical ones, and
/// `tRNS`, the transparency a palette or greyscale picture needs to be drawn
/// right. They are everything a decoder draws from; the rest of a PNG
/// describes the picture rather than being it.
#[cfg(any(target_os = "macos", test))]
const PNG_PICTURE_CHUNKS: [[u8; 4]; 5] = [*b"IHDR", *b"PLTE", *b"tRNS", *b"IDAT", *b"IEND"];

/// Copy the PNG on `source` into `out` keeping only the chunks that draw the
/// picture ([`PNG_PICTURE_CHUNKS`]), and return the bytes written.
///
/// Every other chunk is skipped unread: `eXIf` (EXIF — GPS, camera, `Artist`,
/// `Software`), `iTXt`/`tEXt`/`zTXt` (XMP and text), `iCCP` (an ICC profile,
/// whose description can name the display), and any chunk this code has
/// never heard of. An allowlist, so a chunk a future encoder invents is
/// dropped rather than kept; and PNG chunks do not nest, so there is nowhere
/// else for metadata to hide. Bytes after `IEND` go too.
///
/// The kept chunks are copied **verbatim**, CRCs and all, so the pixels
/// arrive byte for byte with their depth and compression untouched, and the
/// picture is never decoded: memory is a buffer or two whatever it weighs
/// (`docs/performance/memory.md`).
///
/// `Err` for anything that is not a whole PNG — no signature, a first chunk
/// that is not `IHDR`, a length past the format's 2³¹ − 1, a chunk cut short,
/// no `IEND` — and for a write `out` refuses, so a [`CappedWriter`] past its
/// cap stops the copy. Pure over the reader and the writer.
#[cfg(any(target_os = "macos", test))]
fn strip_png_metadata(source: &mut impl Read, out: &mut dyn Write) -> Result<u64, String> {
    let not_png = |why: &str| format!("the converted image is not a whole PNG: {why}");
    let copy_failed = |e: io::Error| format!("could not copy the image: {e}");
    let mut signature = [0; 8];
    if source.read_exact(&mut signature).is_err() || signature != PNG_SIGNATURE {
        return Err(not_png("no PNG signature"));
    }
    out.write_all(&signature).map_err(copy_failed)?;
    let mut written = PNG_SIGNATURE.len() as u64;
    let mut first = true;
    loop {
        let mut header = [0; 8];
        source
            .read_exact(&mut header)
            .map_err(|_| not_png("it ends before its IEND chunk"))?;
        let [l0, l1, l2, l3, k0, k1, k2, k3] = header;
        let length = u32::from_be_bytes([l0, l1, l2, l3]);
        let kind = [k0, k1, k2, k3];
        if length > 0x7FFF_FFFF {
            return Err(not_png("a chunk is longer than the format allows"));
        }
        if first && kind != *b"IHDR" {
            return Err(not_png("its first chunk is not IHDR"));
        }
        first = false;
        // The chunk's data and the four-byte CRC after it.
        let body = u64::from(length) + 4;
        let mut chunk = source.by_ref().take(body);
        let moved = if PNG_PICTURE_CHUNKS.contains(&kind) {
            out.write_all(&header).map_err(copy_failed)?;
            let copied = io::copy(&mut chunk, &mut *out).map_err(copy_failed)?;
            written += header.len() as u64 + copied;
            copied
        } else {
            io::copy(&mut chunk, &mut io::sink()).map_err(copy_failed)?
        };
        if moved < body {
            return Err(not_png("a chunk is cut short"));
        }
        if kind == *b"IEND" {
            return Ok(written);
        }
    }
}

/// Store the PNG at `path` in the paste folder `dir` as its next number with
/// its metadata stripped ([`strip_png_metadata`]) — the macOS conversion's
/// way in (`macos::coerce_into`, `docs/input/image-paste.md`). Through
/// [`store_image`], so the copy is capped at `max`, header-checked and
/// numbered like every other paste, and a refused one leaves nothing in the
/// folder; `path` itself is the caller's to delete.
#[cfg(any(target_os = "macos", test))]
fn store_png_without_metadata(dir: &Path, path: &Path, max: u64) -> Result<PathBuf, StreamError> {
    let file = std::fs::File::open(path)
        .map_err(|e| StreamError::Failed(format!("could not open the converted image: {e}")))?;
    let mut source = io::BufReader::new(file);
    store_image(dir, "png", max, |out| {
        strip_png_metadata(&mut source, out).map(Some)
    })?
    .ok_or_else(|| StreamError::Failed("the converted image held no picture".to_string()))
}

/// Save the first usable image among `files` into the paste folder `dir`, or
/// `None` when no file yields one (the caller falls through to the raw-bytes
/// path).
///
/// A file already in a format the backend accepts ([`accepted_image_extension`])
/// whose header parses (`image::image_dimensions` reads only the header) is
/// **copied verbatim** — no decode, no re-encode: the fast path that makes a
/// file paste effectively instant. Anything else `image::open` can read (it
/// sniffs content, not just the extension) is transcoded to a PNG as before.
/// Either way the result is **our own copy** in the folder, never the user's
/// path — the composer's discard cleanup deletes what this returns
/// (docs/input/image-paste.md).
fn image_from_files(dir: &Path, files: &[PathBuf]) -> Option<Result<PathBuf, String>> {
    for path in files {
        if let Some(ext) = accepted_image_extension(path)
            && image::image_dimensions(path).is_ok()
        {
            return Some(copy_file_into(dir, path, &ext));
        }
    }
    let image = files.iter().find_map(|path| {
        // Sniff the content, not just the extension (`image::open` trusts the
        // extension alone) — a mislabelled image file still decodes.
        image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()
    })?;
    Some(encode_png_into(dir, &image))
}

/// The lowercased extension of `path` when it names a format the backend seam
/// accepts as-is (the codecs this crate compiles: png/jpg/jpeg/gif/webp) —
/// `None` sends the file through the decode-and-transcode path. Pure, tested.
fn accepted_image_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp").then_some(ext)
}

/// Copy `path`'s bytes verbatim into the paste folder under the same `ext` —
/// through [`store_image`], so the copy is capped, header-checked and
/// numbered exactly like a streamed paste.
fn copy_file_into(dir: &Path, path: &Path, ext: &str) -> Result<PathBuf, String> {
    let mut source =
        std::fs::File::open(path).map_err(|e| format!("could not open the image: {e}"))?;
    match store_image(dir, ext, CLIPBOARD_IMAGE_MAX_BYTES, |out| {
        io::copy(&mut source, out)
            .map(Some)
            .map_err(|e| format!("could not copy the image: {e}"))
    }) {
        Ok(Some(stored)) => Ok(stored),
        Ok(None) => Err("the image file was empty".to_string()),
        Err(error) => Err(error.into_message()),
    }
}

/// PNG-encode `image` into the paste folder under its next number — the
/// transcode path for raw clipboard bytes and for file formats not on the
/// verbatim-copy list.
///
/// The encoder writes **into the staging file**, through a buffer, rather
/// than into an in-memory vector that is copied to disk afterwards: that
/// vector grew by doubling to hold a whole screenshot's PNG, and its freed
/// capacity was the largest block the paste released — the one that raised
/// glibc's dynamic `mmap` threshold and turned later same-sized buffers into
/// a permanent residue (`docs/performance/memory.md`).
fn encode_png_into(dir: &Path, image: &image::DynamicImage) -> Result<PathBuf, String> {
    let tmp = staging_file(dir, "png")?;
    {
        let mut out = io::BufWriter::new(tmp.as_file());
        image
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| format!("could not encode the image: {e}"))?;
        out.flush()
            .map_err(|e| format!("could not write the image: {e}"))?;
    }
    keep_numbered(tmp, dir, "png")
}

/// Raw RGBA image bytes on the clipboard (e.g. a screenshot), rebuilt into an
/// [`image::DynamicImage`].
fn clipboard_raw_image(clipboard: &mut arboard::Clipboard) -> Option<image::DynamicImage> {
    let raw = clipboard.get_image().ok()?;
    let width = u32::try_from(raw.width).ok()?;
    let height = u32::try_from(raw.height).ok()?;
    let buffer = image::RgbaImage::from_raw(width, height, raw.bytes.into_owned())?;
    Some(image::DynamicImage::ImageRgba8(buffer))
}

/// The base64 alphabet (RFC 4648, standard `+/` variant).
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 (RFC 4648 — `+/` alphabet, `=` padding, no line wrapping) of
/// `bytes`. Hand-rolled to keep the dependency list lean: it's a few lines, pure,
/// and unit-tested against the RFC vectors. Used to encode the clipboard text for
/// the OSC 52 escape, herdr-core's status message in the OSC 7501 escape
/// (`docs/cli/herdr.md`), and by the LLM backend to embed image attachments as
/// `data:` URLs (`docs/context/context.md`).
#[must_use]
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    base64_encode_into(bytes, &mut out);
    out
}

/// [`base64_encode`], appended onto `out` — so a `data:` URL can be built
/// around a multi-megabyte image in one allocation instead of encoding into a
/// string and copying it into a second one behind the prefix.
pub(crate) fn base64_encode_into(bytes: &[u8], out: &mut String) {
    out.reserve(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(BASE64_ALPHABET[(n >> 18) & 0x3f] as char);
        out.push(BASE64_ALPHABET[(n >> 12) & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            BASE64_ALPHABET[(n >> 6) & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            BASE64_ALPHABET[n & 0x3f] as char
        } else {
            '='
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh, empty paste folder.
    fn store() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// The folder's file names, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn tiny_png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(3, 2, |x, y| {
            image::Rgba([x as u8 * 40, y as u8 * 90, 7, 255])
        })
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
        out.into_inner()
    }

    // ===== a session with no display (docs/input/image-paste.md, docs/distribution/docker.md) =====

    #[cfg(target_os = "linux")]
    #[test]
    fn a_session_with_no_display_is_refused_before_any_clipboard_is_probed() {
        let empty = std::ffi::OsStr::new("");
        for (display, wayland) in [
            (None, None),
            (Some(empty), None),
            (None, Some(empty)),
            (Some(empty), Some(empty)),
        ] {
            let reason = require_display(display, wayland).unwrap_err();
            // The cause, naming both variables: a container user has to know
            // which ones to forward.
            assert!(reason.contains("no desktop clipboard"), "{reason}");
            assert!(reason.contains("DISPLAY"), "{reason}");
            assert!(reason.contains("WAYLAND_DISPLAY"), "{reason}");
            // And what works instead, since Ctrl+V here never will.
            assert!(reason.contains("image file"), "{reason}");
            assert!(reason.contains("read its path"), "{reason}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn either_display_keeps_the_native_paste_path() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let empty = OsStr::new("");
        let x11 = OsStr::new(":0");
        let wayland = OsStr::new("wayland-0");
        // A value this process cannot read as UTF-8 is still a configured
        // display, and the backend's to accept or refuse.
        let not_utf8 = OsStr::from_bytes(b"wayland-\xff");
        for (display, wayland) in [
            (Some(x11), None),
            (None, Some(wayland)),
            (Some(x11), Some(wayland)),
            (Some(empty), Some(wayland)),
            (Some(x11), Some(empty)),
            (None, Some(not_utf8)),
        ] {
            assert_eq!(require_display(display, wayland), Ok(()));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn both_paste_refusals_speak_the_apps_own_name() {
        // Wording ported from a reference tool arrives carrying that tool's
        // name (AGENTS.md *Conventions*), so each sentence is pinned to ours.
        for sentence in [NO_DISPLAY_REASON, UNREACHABLE_HINT] {
            assert!(sentence.contains(crate::APP_NAME), "{sentence}");
        }
    }

    #[test]
    fn an_unreachable_clipboard_keeps_its_cause() {
        let reason = clipboard_unavailable("X11 server connection timed out");
        assert!(
            reason.starts_with("clipboard unavailable: X11 server connection timed out"),
            "{reason}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_unreachable_linux_clipboard_points_at_the_image_file_instead() {
        let reason = clipboard_unavailable("X11 server connection timed out");
        assert!(reason.contains("display"), "{reason}");
        assert!(reason.contains("image file"), "{reason}");
        assert!(reason.contains("read its path"), "{reason}");
    }

    // ===== where a paste is saved (docs/input/image-paste.md) =====

    #[test]
    fn paste_store_dir_is_a_session_folder_under_the_config_home() {
        assert_eq!(
            paste_store_dir(Path::new("/home/me/.alter-zero"), "773c1c6cb321"),
            PathBuf::from("/home/me/.alter-zero/image-cache/773c1c6cb321")
        );
    }

    #[test]
    fn next_image_number_is_one_past_the_highest_numbered_name() {
        assert_eq!(next_image_number([]), 1, "an empty folder starts at 1");
        assert_eq!(next_image_number(["1.png", "2.jpg", "3.png"]), 4);
        // Numbers, not positions: a deleted paste leaves a gap, never a clash.
        assert_eq!(next_image_number(["1.png", "7.png"]), 8);
        // Only numbered names count — an in-flight staging file, a stray
        // note, a dotfile — so nothing else in the folder can shift them.
        assert_eq!(
            next_image_number([
                ".alter-zero-paste-Ab12.png",
                "notes.txt",
                "2.png",
                ".DS_Store"
            ]),
            3
        );
    }

    #[test]
    fn pasted_images_are_numbered_in_paste_order_within_their_folder() {
        let store = store();
        let png = tiny_png();
        let first = stream_encoded_image_into(store.path(), &mut &png[..], "png").unwrap();
        let second = stream_encoded_image_into(store.path(), &mut &png[..], "png").unwrap();
        let pixels = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        let third =
            encode_png_into(store.path(), &image::DynamicImage::ImageRgba8(pixels)).unwrap();
        assert_eq!(first, store.path().join("1.png"));
        assert_eq!(second, store.path().join("2.png"));
        assert_eq!(
            third,
            store.path().join("3.png"),
            "every path numbers from the same folder"
        );
        assert_eq!(
            names(store.path()),
            ["1.png", "2.png", "3.png"],
            "and leaves no staging file behind"
        );
    }

    #[test]
    fn a_paste_never_overwrites_a_picture_already_in_the_folder() {
        let store = store();
        std::fs::write(store.path().join("1.png"), b"someone else's picture").unwrap();
        let png = tiny_png();
        let path = stream_encoded_image_into(store.path(), &mut &png[..], "png").unwrap();
        assert_eq!(path, store.path().join("2.png"));
        assert_eq!(
            std::fs::read(store.path().join("1.png")).unwrap(),
            b"someone else's picture"
        );
    }

    #[test]
    fn the_paste_folder_is_created_on_first_use() {
        // `{config_home}/image-cache/{session}` does not exist until the
        // first paste — a session that never pastes never makes it.
        let store = store();
        let dir = store.path().join("image-cache").join("773c1c6cb321");
        let png = tiny_png();
        let path = stream_encoded_image_into(&dir, &mut &png[..], "png").unwrap();
        assert_eq!(path, dir.join("1.png"));
    }

    // ===== a forked conversation's pictures (docs/sessions/session-lock.md) =====

    #[test]
    fn a_picture_owned_in_a_second_folder_outlives_the_firsts_removal_both_ways() {
        // A fork carries the pictures of the conversation it copies, and each
        // conversation deletes the ones its rewinds and edits let go of: the
        // two must never share a file.
        let (holder, fork) = (store(), store());
        let png = tiny_png();
        let first = holder.path().join("1.png");
        std::fs::write(&first, &png).unwrap();
        let owned = own_image(fork.path(), &first).expect("owned");
        std::fs::remove_file(&first).unwrap();
        assert_eq!(
            std::fs::read(&owned).ok(),
            Some(png.clone()),
            "the holder's rewind took the fork's picture"
        );
        let second = holder.path().join("2.png");
        std::fs::write(&second, &png).unwrap();
        let owned = own_image(fork.path(), &second).expect("owned");
        std::fs::remove_file(&owned).unwrap();
        assert!(
            second.is_file(),
            "the fork's rewind took the holder's picture"
        );
    }

    #[test]
    fn an_owned_picture_takes_the_folders_next_number_and_makes_the_folder() {
        let (holder, home) = (store(), store());
        let fork = home.path().join("image-cache").join("fork");
        let picture = holder.path().join("7.png");
        std::fs::write(&picture, tiny_png()).unwrap();
        let owned = own_image(&fork, &picture).expect("owned");
        assert_eq!(
            owned,
            fork.join("1.png"),
            "the folder made, its first number"
        );
        std::fs::write(fork.join("2.png"), tiny_png()).unwrap();
        let owned = own_image(&fork, &picture).expect("owned");
        assert_eq!(owned, fork.join("3.png"), "past every number taken");
    }

    #[test]
    fn a_picture_already_gone_is_not_owned_and_leaves_no_folder() {
        // Its message keeps the path it had, and the model's note that the
        // picture is unavailable says so, as it would have.
        let (holder, home) = (store(), store());
        let fork = home.path().join("fork");
        assert!(own_image(&fork, &holder.path().join("1.png")).is_err());
        assert!(!fork.exists(), "a folder made for nothing");
    }

    // ===== bounding the store (docs/input/image-paste.md) =====

    /// `(folder, bytes, age-in-days)` → the shape the sweep weighs.
    fn folders(rows: &[(&str, u64, u64)]) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
        let day = std::time::Duration::from_secs(86_400);
        rows.iter()
            .map(|(name, bytes, age)| {
                (
                    PathBuf::from(format!("/c/image-cache/{name}")),
                    *bytes,
                    std::time::UNIX_EPOCH + day * 400 - day * u32::try_from(*age).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn a_store_inside_the_cap_evicts_nothing() {
        let entries = folders(&[("a", 40, 90), ("b", 30, 2)]);
        assert!(
            evictable_paste_dirs(&entries, 100, Path::new("/c/image-cache/b")).is_empty(),
            "an old folder is kept while there is room — a conversation stays resumable"
        );
    }

    #[test]
    fn a_store_over_the_cap_evicts_the_oldest_until_it_fits() {
        // Oldest first, and only as far as the cap needs: the newest
        // conversations keep their pictures.
        let entries = folders(&[("old", 50, 90), ("mid", 50, 40), ("new", 50, 1)]);
        assert_eq!(
            evictable_paste_dirs(&entries, 120, Path::new("/c/image-cache/new")),
            vec![PathBuf::from("/c/image-cache/old")],
            "one eviction is enough to fit 150 into 120"
        );
        assert_eq!(
            evictable_paste_dirs(&entries, 60, Path::new("/c/image-cache/new")),
            vec![
                PathBuf::from("/c/image-cache/old"),
                PathBuf::from("/c/image-cache/mid"),
            ]
        );
    }

    #[test]
    fn the_live_sessions_folder_is_never_evicted() {
        // Even as the oldest and over the cap: the pictures the open
        // conversation is still sending must not go.
        let entries = folders(&[("mine", 500, 900), ("other", 10, 1)]);
        assert_eq!(
            evictable_paste_dirs(&entries, 1, Path::new("/c/image-cache/mine")),
            vec![PathBuf::from("/c/image-cache/other")],
            "everything else goes first, and the live folder stays regardless"
        );
    }

    #[test]
    fn an_empty_folder_goes_whatever_the_cap_says() {
        // A paste that failed after creating the folder leaves an empty one.
        // Deleting it loses nothing, so it never waits for the cap.
        let entries = folders(&[("empty", 0, 3), ("kept", 10, 2)]);
        assert_eq!(
            evictable_paste_dirs(&entries, 10_000, Path::new("/c/image-cache/kept")),
            vec![PathBuf::from("/c/image-cache/empty")]
        );
    }

    #[test]
    fn a_cap_of_zero_means_no_limit() {
        // The `ALTER_ZERO_CHECKPOINT_MAX_BYTES` convention: 0 disables the
        // bound rather than evicting everything.
        let entries = folders(&[("a", 900, 90), ("b", 900, 2)]);
        assert_eq!(
            evictable_paste_dirs(&entries, 0, Path::new("/c/image-cache/b")),
            Vec::<PathBuf>::new()
        );
    }

    // ===== Ctrl+V file fast path (docs/input/image-paste.md) =====

    #[test]
    fn accepted_image_extension_recognises_the_backend_formats() {
        for ok in ["a.png", "b.PNG", "c.jpg", "d.JPEG", "e.gif", "f.webp"] {
            assert!(
                accepted_image_extension(Path::new(ok)).is_some(),
                "{ok} should copy verbatim"
            );
        }
        assert_eq!(
            accepted_image_extension(Path::new("shot.PnG")).as_deref(),
            Some("png"),
            "the extension is lowercased for the saved name"
        );
        for bad in ["a.bmp", "b.txt", "c.tiff", "noext", "d.png.zip"] {
            assert!(
                accepted_image_extension(Path::new(bad)).is_none(),
                "{bad} must go through the decode path"
            );
        }
    }

    #[test]
    fn a_pasted_image_file_is_copied_verbatim_not_transcoded() {
        // A real (tiny) PNG on disk: the fast path must copy its exact bytes
        // into the paste folder — never hand back the user's own path (the
        // discard cleanup deletes what we return; see docs/input/image-paste.md).
        let src_dir = tempfile::tempdir().unwrap();
        let src = src_dir.path().join("shot.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
            .save(&src)
            .unwrap();
        let original = std::fs::read(&src).unwrap();

        let store = store();
        let result =
            image_from_files(store.path(), std::slice::from_ref(&src)).expect("fast path taken");
        let path = result.expect("copy succeeds");
        assert_eq!(
            path,
            store.path().join("1.png"),
            "our own numbered copy, extension preserved — never the user's file"
        );
        assert_eq!(std::fs::read(&path).unwrap(), original, "bytes verbatim");
        assert!(src.exists(), "the user's file is untouched");
    }

    #[test]
    fn a_junk_file_with_an_image_extension_is_rejected() {
        // The extension says png but the header doesn't parse: neither the
        // fast copy nor the decode path can use it, so the file list yields
        // nothing and the caller falls through to the raw-clipboard path.
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake.png");
        std::fs::write(&fake, b"not an image at all").unwrap();
        let store = store();
        assert!(image_from_files(store.path(), &[fake]).is_none());
        assert!(names(store.path()).is_empty(), "nothing saved");
    }

    #[test]
    fn an_unlisted_extension_still_decodes_and_reencodes_to_png() {
        // PNG bytes under an extension the fast path doesn't recognise: the
        // verbatim copy is skipped, but image::open sniffs the content and
        // the fallback transcodes it to a PNG in the folder like before.
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("shot.img");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 8, 7, 255]))
            .save_with_format(&src, image::ImageFormat::Png)
            .unwrap();

        let store = store();
        let result = image_from_files(store.path(), &[src]).expect("decode path taken");
        let path = result.expect("transcode succeeds");
        assert_eq!(path, store.path().join("1.png"));
        assert!(image::open(&path).is_ok(), "the copy is a valid PNG");
    }

    // ===== the streamed clipboard image (docs/input/image-paste.md) =====

    #[test]
    fn a_capped_writer_passes_everything_under_the_cap() {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut out = CappedWriter::new(Vec::new(), 1 << 20);
        std::io::copy(&mut &data[..], &mut out).unwrap();
        assert_eq!(out.into_inner(), data, "bytes verbatim, in order");
    }

    #[test]
    fn a_capped_writer_refuses_a_stream_past_the_cap() {
        use std::io::Read as _;
        let mut out = CappedWriter::new(Vec::new(), 1024);
        let err = std::io::copy(&mut std::io::repeat(7).take(1025), &mut out).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        // Exactly at the cap is fine: the cap bounds the file, it is not a
        // strict inequality that turns a legitimate size into an error.
        let mut out = CappedWriter::new(Vec::new(), 1024);
        std::io::copy(&mut std::io::repeat(7).take(1024), &mut out).unwrap();
        assert_eq!(out.into_inner().len(), 1024);
    }

    #[test]
    fn an_encoded_clipboard_image_streams_verbatim_into_the_folder() {
        // The clipboard already holds a PNG, so its bytes go straight to the
        // saved file — never decoded, never re-encoded, never held whole.
        let store = store();
        let png = tiny_png();
        let path = stream_encoded_image_into_capped(store.path(), &mut &png[..], "png", 1 << 20)
            .expect("the encoded bytes are accepted");
        assert_eq!(path, store.path().join("1.png"));
        assert_eq!(std::fs::read(&path).unwrap(), png, "bytes verbatim");
    }

    #[test]
    fn junk_bytes_on_the_image_target_are_refused_and_leave_no_file() {
        // An owner that advertises image/png but serves garbage: the header
        // check refuses it — the caller falls through to arboard — and the
        // half-written staging file goes with the refusal.
        let store = store();
        let junk = b"definitely not a png".to_vec();
        assert!(
            stream_encoded_image_into_capped(store.path(), &mut &junk[..], "png", 1 << 20).is_err()
        );
        assert!(
            names(store.path()).is_empty(),
            "a refused stream leaves nothing behind"
        );
    }

    #[test]
    fn an_empty_image_target_is_refused_too() {
        let store = store();
        assert!(
            stream_encoded_image_into_capped(store.path(), &mut &b""[..], "png", 1 << 20).is_err()
        );
        assert!(names(store.path()).is_empty());
    }

    #[test]
    fn a_stream_past_the_byte_cap_is_a_refusal_the_caller_can_tell_apart() {
        // A runaway owner is cut off at the cap — and reported as *too large*,
        // not as "nothing here": falling through to arboard would have it
        // decode the very picture the cap exists to keep out of memory.
        use std::io::Read as _;
        let store = store();
        let mut endless = std::io::repeat(0x89).take(4096);
        let err = stream_encoded_image_into_capped(store.path(), &mut endless, "png", 1024)
            .expect_err("refused");
        assert!(err.contains("exceeds"), "{err}");
        assert!(names(store.path()).is_empty());
    }

    #[test]
    fn the_png_fallback_round_trips_the_pixels_exactly() {
        // The decode path's encoder streams into the saved file — no
        // whole-PNG buffer — and PNG is lossless, so what comes back is
        // pixel-identical.
        let store = store();
        let original = image::RgbaImage::from_fn(5, 4, |x, y| {
            image::Rgba([x as u8 * 50, y as u8 * 60, 3, 200])
        });
        let path = encode_png_into(
            store.path(),
            &image::DynamicImage::ImageRgba8(original.clone()),
        )
        .expect("encode");
        assert_eq!(path, store.path().join("1.png"));
        let back = image::open(&path).unwrap().into_rgba8();
        assert_eq!(back.dimensions(), (5, 4));
        assert_eq!(back.into_raw(), original.into_raw());
    }

    // ===== the macOS conversion's metadata strip (docs/input/image-paste.md) =====

    /// What every metadata chunk [`png_with`] writes carries, so a test can
    /// look for it in the bytes. The zlib-wrapped chunks store it
    /// uncompressed, so a search that misses it means it is gone.
    const SECRET: &[u8] = b"SECRET-37.7749N-122.4194W";

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    /// `data` as a zlib stream of one stored (uncompressed) block.
    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        let len = u16::try_from(data.len()).unwrap();
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        [
            &[0x78, 0x01, 0x01][..],
            &len.to_le_bytes(),
            &(!len).to_le_bytes(),
            data,
            &((b << 16) | a).to_be_bytes(),
        ]
        .concat()
    }

    /// One chunk of every kind the strip must drop — the ICC profile, EXIF,
    /// the XMP packet, plain and compressed text, and a private chunk no
    /// decoder has heard of — each carrying [`SECRET`].
    fn metadata_chunks() -> Vec<([u8; 4], Vec<u8>)> {
        let xmp = [
            b"<x:xmpmeta><dc:creator>".as_slice(),
            SECRET,
            b"</dc:creator></x:xmpmeta>",
        ];
        vec![
            (
                *b"iCCP",
                [b"ICC Profile\0\0".as_slice(), &zlib_stored(SECRET)].concat(),
            ),
            (*b"eXIf", [b"MM\0*\0\0\0\x08".as_slice(), SECRET].concat()),
            (
                *b"iTXt",
                [&b"XML:com.adobe.xmp\0\0\0\0\0"[..], &xmp.concat()].concat(),
            ),
            (*b"tEXt", [b"Software\0".as_slice(), SECRET].concat()),
            (
                *b"zTXt",
                [b"Comment\0\0".as_slice(), &zlib_stored(SECRET)].concat(),
            ),
            (*b"prVt", SECRET.to_vec()),
        ]
    }

    /// A PNG of `pixels` — with `palette`'s `PLTE` and `tRNS` when given —
    /// and, when `metadata`, every chunk of [`metadata_chunks`] between its
    /// header and its image data, plus one more `tEXt` after the data. The
    /// encoder is deterministic, so the same picture with and without them
    /// differs by exactly those chunks: stripping one must give the other.
    fn png_with(
        (width, height): (u32, u32),
        (color, depth): (png::ColorType, png::BitDepth),
        palette: Option<(&[u8], &[u8])>,
        pixels: &[u8],
        metadata: bool,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if let Some((plte, trns)) = palette {
            encoder.set_palette(plte);
            encoder.set_trns(trns);
        }
        let mut writer = encoder.write_header().unwrap();
        if metadata {
            for (kind, data) in metadata_chunks() {
                writer
                    .write_chunk(png::chunk::ChunkType(kind), &data)
                    .unwrap();
            }
        }
        writer.write_image_data(pixels).unwrap();
        if metadata {
            let comment = [b"Comment\0".as_slice(), SECRET].concat();
            writer
                .write_chunk(png::chunk::ChunkType(*b"tEXt"), &comment)
                .unwrap();
        }
        writer.finish().unwrap();
        out
    }

    const RGBA8: (png::ColorType, png::BitDepth) = (png::ColorType::Rgba, png::BitDepth::Eight);

    /// A 4×3 picture's RGBA bytes, 8 bits a sample.
    fn rgba8_pixels() -> Vec<u8> {
        (0..4 * 3 * 4).map(|i| (i * 21 % 256) as u8).collect()
    }

    /// [`strip_png_metadata`] over `png` in memory, its count checked.
    fn strip(png: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let written = strip_png_metadata(&mut &png[..], &mut out)?;
        assert_eq!(written, out.len() as u64, "the count is what was written");
        Ok(out)
    }

    #[test]
    fn the_strip_keeps_only_the_chunks_that_draw_the_picture() {
        let dirty = png_with((4, 3), RGBA8, None, &rgba8_pixels(), true);
        assert!(contains(&dirty, SECRET), "the fixture carries its metadata");
        let stripped = strip(&dirty).expect("a whole PNG");
        assert!(!contains(&stripped, SECRET), "no metadata survives");
        // The picture's own chunks come through verbatim — CRCs, compression
        // and all — so the strip is exactly the picture without the rest.
        assert_eq!(
            stripped,
            png_with((4, 3), RGBA8, None, &rgba8_pixels(), false)
        );
        let back = image::load_from_memory(&stripped).expect("still a PNG");
        assert_eq!(back.into_rgba8().into_raw(), rgba8_pixels());
    }

    #[test]
    fn a_png_with_nothing_to_strip_comes_through_byte_for_byte() {
        let clean = png_with((4, 3), RGBA8, None, &rgba8_pixels(), false);
        assert_eq!(strip(&clean).unwrap(), clean);
    }

    #[test]
    fn a_sixteen_bit_picture_keeps_its_depth() {
        // AppKit's PNG of a 16-bit TIFF may well be 16-bit itself: the strip
        // never decodes, so the samples come through as they are.
        let shape = (png::ColorType::Rgba, png::BitDepth::Sixteen);
        let pixels: Vec<u8> = (0..4 * 3 * 8).map(|i| (i * 37 % 256) as u8).collect();
        let stripped = strip(&png_with((4, 3), shape, None, &pixels, true)).unwrap();
        assert_eq!(stripped, png_with((4, 3), shape, None, &pixels, false));
        assert!(matches!(
            image::load_from_memory(&stripped).unwrap(),
            image::DynamicImage::ImageRgba16(_)
        ));
    }

    #[test]
    fn a_palette_picture_keeps_its_palette_and_transparency() {
        // PLTE and tRNS are the picture, not a description of it: red at
        // half alpha, then opaque green.
        let shape = (png::ColorType::Indexed, png::BitDepth::Eight);
        let palette = (&[255, 0, 0, 0, 255, 0][..], &[128][..]);
        let pixels = [0, 1, 1, 0];
        let stripped = strip(&png_with((2, 2), shape, Some(palette), &pixels, true)).unwrap();
        assert_eq!(
            stripped,
            png_with((2, 2), shape, Some(palette), &pixels, false)
        );
        let back = image::load_from_memory(&stripped).unwrap().into_rgba8();
        assert_eq!(back.get_pixel(0, 0).0, [255, 0, 0, 128]);
        assert_eq!(back.get_pixel(1, 0).0, [0, 255, 0, 255]);
    }

    #[test]
    fn bytes_after_the_end_of_the_picture_are_dropped() {
        let clean = png_with((4, 3), RGBA8, None, &rgba8_pixels(), false);
        assert_eq!(strip(&[&clean[..], SECRET].concat()).unwrap(), clean);
    }

    #[test]
    fn the_strip_refuses_anything_but_a_whole_png() {
        let clean = png_with((4, 3), RGBA8, None, &rgba8_pixels(), false);
        let dirty = png_with((4, 3), RGBA8, None, &rgba8_pixels(), true);
        let signature = &clean[..8];
        // Signature (8) + IHDR (25): what follows starts at the image data.
        let no_header = [signature, &clean[33..]].concat();
        let too_long = [signature, &0x8000_0000_u32.to_be_bytes(), b"IHDR"].concat();
        for (what, bytes) in [
            ("nothing", &b""[..]),
            ("a GIF", &b"GIF89a\x01\x00\x01\x00"[..]),
            ("a bare signature", signature),
            ("a first chunk that is not IHDR", &no_header),
            ("a chunk longer than the format allows", &too_long),
            (
                "a picture cut inside its image data",
                &clean[..clean.len() - 20],
            ),
            ("a picture cut inside a chunk it drops", &dirty[..60]),
            ("a picture with no IEND", &clean[..clean.len() - 12]),
        ] {
            assert!(strip(bytes).is_err(), "{what} is refused");
        }
    }

    #[test]
    fn a_converted_png_is_stored_stripped_as_the_folders_next_number() {
        // The macOS conversion's way in: AppKit's PNG, metadata and all, is
        // the source, and what takes the number is the stripped copy.
        let store = store();
        let source = tempfile::tempdir().unwrap();
        let converted = source.path().join("appkit.png");
        std::fs::write(
            &converted,
            png_with((4, 3), RGBA8, None, &rgba8_pixels(), true),
        )
        .unwrap();
        let path = store_png_without_metadata(store.path(), &converted, 1 << 20).expect("stored");
        assert_eq!(path, store.path().join("1.png"));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            png_with((4, 3), RGBA8, None, &rgba8_pixels(), false)
        );
        assert_eq!(names(store.path()), ["1.png"], "no staging file is left");
    }

    #[test]
    fn a_conversion_that_is_not_a_png_is_refused_and_leaves_nothing() {
        let store = store();
        let source = tempfile::tempdir().unwrap();
        let converted = source.path().join("appkit.png");
        std::fs::write(&converted, b"definitely not a png").unwrap();
        assert!(matches!(
            store_png_without_metadata(store.path(), &converted, 1 << 20),
            Err(StreamError::Failed(_))
        ));
        assert!(names(store.path()).is_empty());
    }

    #[test]
    fn a_conversion_past_the_byte_cap_is_refused_as_too_large() {
        // The cap every other paste path keeps: a refusal the caller can
        // tell apart, with nothing left in the folder.
        let store = store();
        let source = tempfile::tempdir().unwrap();
        let converted = source.path().join("appkit.png");
        std::fs::write(
            &converted,
            png_with((4, 3), RGBA8, None, &rgba8_pixels(), false),
        )
        .unwrap();
        assert!(matches!(
            store_png_without_metadata(store.path(), &converted, 16),
            Err(StreamError::TooLarge(_))
        ));
        assert!(names(store.path()).is_empty());
    }

    #[test]
    fn base64_encode_matches_the_rfc_vectors() {
        // RFC 4648 §10 — exercises the 0/1/2 trailing-pad cases and empty input.
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn base64_encode_handles_high_bytes() {
        // Non-ASCII bytes (e.g. a UTF-8 multibyte char) encode by their raw bytes.
        assert_eq!(base64_encode(&[0xff, 0xfe, 0xfd]), "//79");
    }
}
