//! Private Unix transport for shared chats (`docs/agents/agent-center.md`).
//! Only the rollout's writer advertises, and only while it holds
//! the lock (`docs/sessions/session-lock.md`). This is not a second lock:
//! discovery is a hint and the join must still verify the conversation ID.
//!
//! Keep the name short even for deep sessions roots and independent of the
//! terminal's TMPDIR. Hash canonical path bytes, not a lossy string or the
//! inode a rewrite replaces. A protocol break gets a new name prefix.

use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{self as unix, AtFlags, Mode, OFlags};
use rustix::io::Errno;
use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{UnixListener, UnixSocket, UnixStream};

use crate::tui::host::process_uid;

fn directory() -> PathBuf {
    PathBuf::from(format!("/tmp/alter-zero-mirror-{}", process_uid()))
}

fn socket_name(rollout: &Path) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::os::unix::ffi::OsStrExt;

    let digest = Sha256::digest(rollout.canonicalize()?.as_os_str().as_bytes());
    Ok(format!("v{}-{digest:.32x}.sock", super::wire::VERSION))
}

/// Reject a pre-planted directory rather than trying to fix its mode. Pin
/// the directory for all lookups and unlinks, even if its name is replaced.
fn private_dir(root: &Path) -> io::Result<OwnedFd> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW;
    let dir = unix::open(root, flags, Mode::empty())?;
    check_private(&dir)?;
    Ok(dir)
}

fn check_private(dir: &OwnedFd) -> io::Result<()> {
    let meta = unix::fstat(dir)?;
    if meta.st_uid != process_uid() || Mode::from_raw_mode(meta.st_mode) != Mode::RWXU {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "unsafe attachment directory",
        ));
    }
    Ok(())
}

fn authenticated(stream: UnixStream, expected_uid: u32) -> io::Result<UnixStream> {
    if stream.peer_cred()?.uid() != expected_uid {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "attachment peer belongs to another user",
        ));
    }
    Ok(stream)
}

#[derive(Debug)]
pub(super) struct Listener {
    socket: UnixListener,
}

impl Listener {
    pub(super) async fn accept(&self) -> io::Result<UnixStream> {
        let (stream, _) = self.socket.accept().await?;
        authenticated(stream, process_uid())
    }
}

/// Armed immediately after bind, even if listen or registration fails.
#[derive(Debug)]
pub(super) struct Binding {
    dir: OwnedFd,
    name: String,
    id: (unix::Dev, u64),
}

impl Drop for Binding {
    fn drop(&mut self) {
        let _ = unlink_if_same(&self.dir, &self.name, self.id);
    }
}

/// The lock serializes publishers. Also check the filesystem identity just
/// before unlinking: an old listener may outlive its name and a new bind.
fn unlink_if_same(dir: &OwnedFd, name: &str, id: (unix::Dev, u64)) -> io::Result<()> {
    check_private(dir)?;
    if socket_id(dir, name)? != id {
        return Err(ErrorKind::AddrInUse.into());
    }
    Ok(unix::unlinkat(dir, name, AtFlags::empty())?)
}

fn bind(root: &Path, name: String) -> io::Result<(Binding, Listener)> {
    if let Err(e) = unix::mkdir(root, Mode::RWXU)
        && e != Errno::EXIST
    {
        return Err(e.into());
    }
    let dir = private_dir(root)?;
    let path = root.join(&name);
    let socket = UnixSocket::new_stream()?;
    if let Err(e) = socket.bind(&path) {
        if e.kind() != ErrorKind::AddrInUse {
            return Err(e);
        }
        let id = socket_id(&dir, &name)?;
        if !refused(&path) {
            return Err(e);
        }
        unlink_if_same(&dir, &name, id)?;
        socket.bind(&path)?;
    }
    let id = socket_id(&dir, &name)?;
    let binding = Binding { dir, name, id };
    let listener = Listener {
        socket: socket.listen(32)?,
    };
    Ok((binding, listener))
}

/// Check a collision without waiting on a full accept queue on the TUI
/// thread. Only an immediate refusal is evidence of a stale pathname.
fn refused(path: &Path) -> bool {
    use std::task::{Context, Poll, Waker};

    let mut cx = Context::from_waker(Waker::noop());
    let attempt = std::pin::pin!(UnixStream::connect(path));
    matches!(attempt.poll(&mut cx), Poll::Ready(Err(e)) if e.kind() == ErrorKind::ConnectionRefused)
}

/// Called on the Tokio runtime, only after the locked file exists.
pub(super) fn listen(rollout: &Path) -> io::Result<(Binding, Listener)> {
    bind(&directory(), socket_name(rollout)?)
}

fn socket_id(dir: &OwnedFd, name: &str) -> io::Result<(unix::Dev, u64)> {
    let meta = unix::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if meta.st_uid != process_uid()
        || unix::FileType::from_raw_mode(meta.st_mode) != unix::FileType::Socket
    {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "unsafe attachment socket",
        ));
    }
    Ok((meta.st_dev, meta.st_ino))
}

fn lookup(root: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = private_dir(root)?;
    socket_id(&dir, name)?;
    Ok(root.join(name))
}

async fn join(root: &Path, name: &str) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(lookup(root, name)?).await?;
    authenticated(stream, process_uid())
}

pub(super) async fn connect(rollout: &Path) -> io::Result<UnixStream> {
    join(&directory(), &socket_name(rollout)?).await
}

/// Inventory prefilter only: no connect, directory creation or stale cleanup.
/// A crash can leave a matching entry; only the handshake proves liveness.
pub(super) fn offered(rollout: &Path) -> bool {
    socket_name(rollout)
        .and_then(|name| lookup(&directory(), &name))
        .is_ok()
}

fn invalid_length() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "invalid attachment frame length")
}

/// One big-endian u32 byte count and that many bytes of JSON. A cancelled
/// read or write can leave a partial frame: discard the connection with it.
pub(super) async fn read<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    read_message(stream, limit, limit).await
}

// The high bit means another full-sized part follows. Only the live
// endpoints accept multipart messages, never the hello or inventory.
const MORE: u32 = 1 << 31;

/// A reflow or a bracketed paste must reach its destination atomically.
/// Bound the aggregate as well as each part and reject short continuations.
pub(super) async fn read_message<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    part: usize,
    limit: usize,
) -> io::Result<T> {
    let mut bytes = Vec::new();
    loop {
        let prefix = stream.read_u32().await?;
        let len = (prefix & !MORE) as usize;
        let more = prefix & MORE != 0;
        let start = bytes.len();
        if len == 0
            || len > part
            || len > limit - start
            || more && (len != part || start + len == limit)
        {
            return Err(invalid_length());
        }
        bytes.resize(start + len, 0);
        stream.read_exact(&mut bytes[start..]).await?;
        if !more {
            return Ok(serde_json::from_slice(&bytes)?);
        }
        // An inventory or a first part must never starve other chats.
        tokio::task::yield_now().await;
    }
}

/// Serialize straight into the frame, stopping at the limit rather than
/// building an unbounded value before deciding whether it fits.
struct Frame {
    bytes: Vec<u8>,
    remaining: usize,
}

impl io::Write for Frame {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(invalid_length());
        }
        // Keep geometric growth, but don't double past the budget for a
        // closing brace or the four bytes the prefix took.
        let len = self.bytes.len();
        if bytes.len() > self.bytes.capacity() - len {
            let grow = len.clamp(bytes.len(), self.remaining);
            self.bytes.try_reserve_exact(grow)?;
        }
        self.bytes.extend_from_slice(bytes);
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) async fn write(
    stream: &mut (impl AsyncWrite + Unpin),
    value: &impl Serialize,
    limit: usize,
) -> io::Result<()> {
    write_message(stream, value, limit, limit).await
}

pub(super) async fn write_message(
    stream: &mut (impl AsyncWrite + Unpin),
    value: &impl Serialize,
    part: usize,
    limit: usize,
) -> io::Result<()> {
    const PREFIX: usize = size_of::<u32>();
    let mut frame = Frame {
        bytes: vec![0; PREFIX],
        remaining: limit.min((MORE - 1) as usize),
    };
    serde_json::to_writer(&mut frame, value)?;
    // Reuse the four bytes preceding each part once the previous part is
    // on the wire. Ordinary key and region updates still use one write.
    let mut remaining = frame.bytes.as_mut_slice();
    loop {
        let len = (remaining.len() - PREFIX).min(part);
        let more = remaining.len() > PREFIX + len;
        let prefix = len as u32 | if more { MORE } else { 0 };
        remaining[..PREFIX].copy_from_slice(&prefix.to_be_bytes());
        stream.write_all(&remaining[..PREFIX + len]).await?;
        if !more {
            break;
        }
        remaining = &mut remaining[len..];
        tokio::task::yield_now().await;
    }
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    #[tokio::test]
    async fn only_the_listener_creates_a_directory_and_it_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d");
        assert!(lookup(&root, "s").is_err());
        assert!(join(&root, "s").await.is_err());
        assert!(!root.exists());
        let (_binding, host) = bind(&root, "s".into()).unwrap();
        let meta = root.symlink_metadata().unwrap();
        assert!(meta.is_dir());
        assert_eq!(meta.uid(), rustix::process::geteuid().as_raw());
        assert_eq!(meta.mode() & 0o7777, 0o700);
        assert_eq!(lookup(&root, "s").unwrap(), root.join("s"));
        let mut viewer = join(&root, "s").await.unwrap();
        let mut writer = host.accept().await.unwrap();
        write(&mut writer, &42, 2).await.unwrap();
        assert_eq!(read::<u32>(&mut viewer, 2).await.unwrap(), 42);
    }

    #[tokio::test]
    async fn neither_side_trusts_or_repairs_a_shared_or_symlinked_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d");
        let alias = dir.path().join("a");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&root, &alias).unwrap();
        let _host = std::os::unix::net::UnixListener::bind(root.join("s")).unwrap();
        for (path, mode) in [(&alias, 0o700), (&root, 0o750), (&root, 0o707)] {
            fs::set_permissions(&root, fs::Permissions::from_mode(mode)).unwrap();
            assert!(lookup(path, "s").is_err());
            assert!(join(path, "s").await.is_err());
            assert!(bind(path, "new".into()).is_err());
            assert_eq!(root.metadata().unwrap().mode() & 0o7777, mode);
            assert!(!root.join("new").exists());
        }
    }

    #[test]
    fn a_failed_runtime_registration_leaves_no_socket_behind() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        drop(runtime);
        let _entered = handle.enter();
        assert!(bind(&root, "s".into()).is_err());
        assert!(!root.join("s").exists());
    }

    #[tokio::test]
    async fn dropping_a_listener_unpublishes_only_its_own_socket() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d");
        let path = root.join("s");
        let first = bind(&root, "s".into()).unwrap();
        fs::remove_file(&path).unwrap();
        let second = bind(&root, "s".into()).unwrap();
        drop(first);
        join(&root, "s")
            .await
            .expect("the replacement is still listening");
        drop(second);
        assert!(!path.exists(), "drop must withdraw the offer");
    }

    #[tokio::test]
    async fn a_directory_that_stopped_being_private_is_no_longer_safe_to_unlink_in() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d");
        let host = bind(&root, "s".into()).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o770)).unwrap();
        drop(host);
        assert!(root.join("s").exists());
    }

    #[tokio::test]
    async fn cleanup_stays_with_the_directory_we_opened() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("d");
        let moved = dir.path().join("m");
        let first = bind(&root, "s".into()).unwrap();
        fs::rename(&root, &moved).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("s"), "replacement").unwrap();
        drop(first);
        assert_eq!(fs::read(root.join("s")).unwrap(), b"replacement");
        assert!(!moved.join("s").exists());
    }

    #[tokio::test]
    async fn only_the_writer_reclaims_a_refused_socket_never_a_live_listener() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("s");
        let first = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let original = path.symlink_metadata().unwrap().ino();
        assert_eq!(
            bind(root, "s".into()).unwrap_err().kind(),
            ErrorKind::AddrInUse
        );
        assert_eq!(path.symlink_metadata().unwrap().ino(), original);
        drop(first); // a crash leaves the socket behind
        assert!(lookup(root, "s").is_ok(), "an offer isn't proof of life");
        assert_eq!(
            join(root, "s").await.unwrap_err().kind(),
            ErrorKind::ConnectionRefused
        );
        assert_eq!(path.symlink_metadata().unwrap().ino(), original);
        let _new = bind(root, "s".into()).unwrap();
        join(root, "s").await.unwrap();
    }

    #[tokio::test]
    async fn the_kernel_peer_uid_must_match_even_inside_a_private_directory() {
        let dir = tempfile::tempdir().unwrap();
        let host = UnixListener::bind(dir.path().join("s")).unwrap();
        // Each refusal closes the stream. Keep the other end alive for the
        // credential lookup: macOS reports NotConnected once its peer exits.
        for test_viewer in [true, false] {
            let viewer = UnixStream::connect(dir.path().join("s")).await.unwrap();
            let (writer, _) = host.accept().await.unwrap();
            let (stream, _peer) = if test_viewer {
                (viewer, writer)
            } else {
                (writer, viewer)
            };
            let error = authenticated(stream, process_uid().wrapping_add(1)).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        }
    }

    #[tokio::test]
    async fn a_regular_file_or_symlink_is_neither_an_offer_nor_a_stale_socket() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
        let _host = std::os::unix::net::UnixListener::bind(root.join("s")).unwrap();
        fs::write(root.join("f"), "keep").unwrap();
        symlink("s", root.join("a")).unwrap();
        symlink("missing", root.join("b")).unwrap();
        for name in ["f", "a", "b"] {
            assert!(lookup(root, name).is_err());
            assert!(join(root, name).await.is_err());
            assert!(bind(root, name.into()).is_err());
        }
        assert_eq!(fs::read(root.join("f")).unwrap(), b"keep");
        assert!(root.join("a").is_symlink());
        assert!(root.join("b").is_symlink());
    }

    #[test]
    fn discovery_is_short_versioned_and_keyed_by_canonical_path_bytes() {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir().unwrap();
        let uid = rustix::process::geteuid().as_raw();
        assert_eq!(
            directory(),
            PathBuf::from(format!("/tmp/alter-zero-mirror-{uid}"))
        );
        let subdir = dir.path().join("x".repeat(150));
        fs::create_dir(&subdir).unwrap();
        // APFS rejects invalid UTF-8 filenames. Exercise canonicalization
        // with real non-ASCII files there, and lossily equal names on Linux.
        #[cfg(target_os = "macos")]
        let names = ["fileα".as_bytes(), "fileβ".as_bytes()];
        #[cfg(not(target_os = "macos"))]
        let names = [b"file\x80".as_slice(), b"file\x81".as_slice()];
        let [rollout, other] = names.map(|name| subdir.join(OsStr::from_bytes(name)));
        let link = dir.path().join("link");
        fs::write(&rollout, "{}").unwrap();
        fs::write(&other, "{}").unwrap();
        symlink(&rollout, &link).unwrap();
        let name = socket_name(&rollout).unwrap();
        let hash = format!(
            "{:x}",
            Sha256::digest(rollout.canonicalize().unwrap().as_os_str().as_bytes())
        );
        assert_eq!(
            name,
            format!("v{}-{}.sock", super::super::wire::VERSION, &hash[..32])
        );
        assert_eq!(socket_name(&link).unwrap(), name);
        assert_ne!(socket_name(&other).unwrap(), name);
        fs::rename(&other, &rollout).unwrap();
        assert_eq!(
            socket_name(&rollout).unwrap(),
            name,
            "a rewrite is the same conversation"
        );
    }

    #[tokio::test]
    async fn a_missing_rollout_never_creates_an_offer() {
        let dir = tempfile::tempdir().unwrap();
        let rollout = dir.path().join("missing");
        assert!(!offered(&rollout));
        assert!(connect(&rollout).await.is_err());
        assert!(listen(&rollout).is_err());
        assert!(!rollout.exists());
    }

    #[tokio::test]
    async fn the_prefix_counts_json_bytes_and_each_read_takes_only_one_frame() {
        let mut wire = Vec::new();
        let mut stream = tokio::io::BufWriter::new(&mut wire);
        write(&mut stream, &"é\n", 6).await.unwrap();
        write(&mut stream, &42, usize::MAX).await.unwrap();
        assert_eq!(wire, b"\0\0\0\x06\"\xc3\xa9\\n\"\0\0\0\x0242");
        let mut stream = &wire[..];
        assert_eq!(read::<String>(&mut stream, 6).await.unwrap(), "é\n");
        assert_eq!(read::<u32>(&mut stream, 2).await.unwrap(), 42);
        assert!(stream.is_empty());
    }

    #[tokio::test]
    async fn an_oversize_write_sends_nothing_not_even_a_prefix() {
        let mut wire = Vec::new();
        for limit in [0, 5] {
            let error = write(&mut wire, &"é\n", limit).await.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
            assert!(wire.is_empty());
        }
    }

    #[test]
    fn the_last_bytes_at_the_limit_do_not_double_the_frame_allocation() {
        use std::io::Write;
        let mut frame = Frame {
            bytes: vec![0; 4],
            remaining: 1024,
        };
        for _ in 0..1024 {
            frame.write_all(b"x").unwrap();
        }
        assert_eq!(frame.bytes.len(), 1028);
        assert_eq!(frame.bytes.capacity(), 1028);
    }

    #[tokio::test]
    async fn the_budget_stops_serialization_not_just_the_final_write() {
        struct Large;
        impl Serialize for Large {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                let mut seq = serializer.serialize_seq(None)?;
                seq.serialize_element(&"too long")?;
                panic!("serialized past the budget");
            }
        }
        let mut wire = Vec::new();
        let error = write(&mut wire, &Large, 4).await.unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(wire.is_empty());
    }

    #[tokio::test]
    async fn an_invalid_length_is_refused_from_the_prefix_alone() {
        for length in [0_u32, 9, u32::MAX] {
            let prefix = length.to_be_bytes();
            let error = read::<u32>(&mut &prefix[..], 8).await.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
        }
    }

    #[tokio::test]
    async fn a_short_frame_is_not_a_value_and_a_frame_must_be_one_json_value() {
        for bytes in [&b"\0\0"[..], b"\0\0\0\x0312"] {
            let error = read::<u32>(&mut &*bytes, 3).await.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
        }
        for bytes in [b"\0\0\0\x031 2", b"\0\0\0\x03bad"] {
            let error = read::<u32>(&mut &bytes[..], 3).await.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
        }
    }
}
