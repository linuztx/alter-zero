//! This user's local connections for the agent command center
//! (`docs/sessions/agent-center.md`). Like the herdr integration, the
//! listener speaks only to peers on this computer. A registration names a
//! running terminal, including one that has yet to create a rollout.

use std::path::{Path, PathBuf};
use std::{fs, io};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};

#[derive(Clone)]
pub(super) struct Directory {
    root: PathBuf,
    prefix: String,
}

pub(super) struct Listener {
    path: PathBuf,
    registration: platform::Registration,
    server: platform::Server,
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "not a private local session",
    )
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Directory {
    /// A fixed-length scope keeps even a long config home within a macOS
    /// socket address. Paths through a symlink find the same conversations.
    pub(super) fn for_home(home: &Path) -> io::Result<Self> {
        let root = platform::root()?;
        if !home.is_dir() {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.recursive(true).create(home)?;
        }
        let home = home.canonicalize()?;
        let digest = Sha256::digest(home.as_os_str().as_encoded_bytes());
        let hex = format!("{digest:x}");
        Ok(Self {
            root,
            prefix: format!("{}-", &hex[..32]),
        })
    }

    /// Candidates only. The picker asks each for status, skipping anyone
    /// who has gone away in the meantime.
    pub(super) fn list(&self) -> io::Result<Vec<String>> {
        platform::check_dir(&self.root)?;
        Ok(fs::read_dir(&self.root)?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let id = name.to_str()?.strip_prefix(&self.prefix)?;
                (valid_id(id) && platform::registration(&entry.path()).is_ok())
                    .then(|| id.to_string())
            })
            .collect())
    }

    fn endpoint(&self, id: &str) -> io::Result<PathBuf> {
        if !valid_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid terminal id",
            ));
        }
        platform::check_dir(&self.root)?;
        Ok(self.root.join(format!("{}{id}", self.prefix)))
    }

    pub(super) fn bind(&self, id: &str) -> io::Result<Listener> {
        let path = self.endpoint(id)?;
        let (server, registration) = platform::bind(&path)?;
        Ok(Listener {
            path,
            registration,
            server,
        })
    }

    pub(super) async fn connect(
        &self,
        id: &str,
    ) -> io::Result<impl AsyncRead + AsyncWrite + Unpin + Send + 'static + use<>> {
        platform::connect(&self.endpoint(id)?).await
    }
}

impl Listener {
    pub(super) async fn accept(
        &mut self,
    ) -> io::Result<impl AsyncRead + AsyncWrite + Unpin + Send + 'static + use<>> {
        platform::accept(&mut self.server, &self.registration).await
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unregister(&self.path, &self.registration);
    }
}

/// Never remove a different entry that appeared since the bind or probe.
fn unregister(path: &Path, expected: &platform::Registration) {
    if platform::registration(path).is_ok_and(|found| &found == expected) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
    use tokio::net::{UnixListener, UnixStream};

    pub(super) type Server = UnixListener;
    pub(super) type Registration = (u64, u64);

    fn uid() -> u32 {
        rustix::process::geteuid().as_raw()
    }

    // Unix socket credentials (including macOS getpeereid) and directory
    // ownership both use the effective account. Refuse set-ID execution
    // before publishing or discovering any endpoints.
    fn check_uid(actual: u32) -> io::Result<()> {
        if actual != uid() {
            return Err(denied());
        }
        Ok(())
    }

    pub(super) fn root() -> io::Result<PathBuf> {
        check_uid(rustix::process::getuid().as_raw())?;
        // A short, sticky system directory even under a long TMPDIR. A
        // directory planted here by another user must fail closed.
        let path = PathBuf::from(format!("/tmp/az-agents-{}", uid()));
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)?;
        check_dir(&path)?;
        Ok(path)
    }

    pub(super) fn check_dir(path: &Path) -> io::Result<()> {
        let meta = path.symlink_metadata()?;
        if !meta.is_dir() || meta.mode() & 0o777 != 0o700 {
            return Err(denied());
        }
        check_uid(meta.uid())
    }

    pub(super) fn registration(path: &Path) -> io::Result<Registration> {
        let meta = path.symlink_metadata()?;
        if !meta.file_type().is_socket() {
            return Err(denied());
        }
        check_uid(meta.uid())?;
        Ok((meta.dev(), meta.ino()))
    }

    pub(super) fn bind(path: &Path) -> io::Result<(Server, Registration)> {
        // Advertise only after listen succeeds. A probe in the gap between
        // bind and listen would mistake a new session for a crashed one.
        let pending = path.with_extension("new");
        let server = UnixListener::bind(&pending)?;
        tempfile::TempPath::try_from_path(pending)?.persist_noclobber(path)?;
        Ok((server, registration(path)?))
    }

    fn same_user(stream: UnixStream) -> io::Result<UnixStream> {
        check_uid(stream.peer_cred()?.uid())?;
        Ok(stream)
    }

    pub(super) async fn connect(path: &Path) -> io::Result<UnixStream> {
        let registered = registration(path)?;
        match UnixStream::connect(path).await {
            Ok(stream) => same_user(stream),
            Err(error) => {
                if error.kind() == io::ErrorKind::ConnectionRefused {
                    unregister(path, &registered);
                }
                Err(error)
            }
        }
    }

    pub(super) async fn accept(listener: &mut Server, _: &Registration) -> io::Result<UnixStream> {
        same_user(listener.accept().await?.0)
    }

    #[test]
    fn mismatched_real_or_peer_uid_cannot_share_control() {
        check_uid(uid()).unwrap();
        let other = uid().wrapping_add(1);
        assert_eq!(
            check_uid(other).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::io::{Read, Write};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use std::path::{Component, Prefix};
    use std::time::Duration;
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };
    use tokio::time::{sleep, timeout};
    use windows_permissions::constants::{
        AccessRights, SeObjectType,
        SeObjectType::{SE_FILE_OBJECT, SE_KERNEL_OBJECT},
        SecurityInformation as Info,
    };
    use windows_permissions::{Acl, LocalBox, SecurityDescriptor, utilities, wrappers};

    // Only connection setup is timed. A quiet chat remains attached and
    // wakes no timer. Leave room for a busy peer to finish a frame.
    const HANDSHAKE: Duration = Duration::from_secs(1);
    const ERROR_PIPE_BUSY: i32 = 231;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const SECURITY: Info = Info::Owner.union(Info::Dacl).union(Info::Label);

    pub(super) type Registration = [u8; 32];

    pub(super) struct Server {
        name: String,
        listening: NamedPipeServer,
    }

    // An ordinary shell and an Administrator shell can share the same SID.
    // Protect both the proof key and the pipe against reads and writes from
    // a lower integrity level. Neither a PID nor a name authenticates a peer.
    fn private_descriptor() -> io::Result<LocalBox<SecurityDescriptor>> {
        let sid = utilities::current_process_sid()?;
        let elevated = check_elevation::is_elevated()
            .map_err(|code| io::Error::from_raw_os_error(code as i32))?;
        let level = if elevated { "HI" } else { "ME" };
        format!("O:{sid}D:P(A;;FA;;;{sid})S:(ML;;NRNW;;;{level})").parse()
    }

    fn same_entry(actual: Option<&Acl>, expected: Option<&Acl>) -> bool {
        let (Some(a), Some(b)) = (
            actual
                .filter(|acl| acl.len() == 1)
                .and_then(|acl| acl.get_ace(0)),
            expected.and_then(|acl| acl.get_ace(0)),
        ) else {
            return false;
        };
        a.ace_type() == b.ace_type()
            && a.flags() == b.flags()
            && a.mask() == b.mask()
            && a.sid() == b.sid()
    }

    fn check_private(handle: &impl AsRawHandle, kind: SeObjectType) -> io::Result<()> {
        let actual = wrappers::GetSecurityInfo(handle, kind, SECURITY)?;
        let expected = private_descriptor()?;
        if actual.owner() != expected.owner()
            || !same_entry(actual.dacl(), expected.dacl())
            || !same_entry(actual.sacl(), expected.sacl())
        {
            return Err(denied());
        }
        Ok(())
    }

    fn protect(handle: &mut impl AsRawHandle, kind: SeObjectType) -> io::Result<()> {
        let sd = private_descriptor()?;
        wrappers::SetSecurityInfo(
            handle,
            kind,
            SECURITY | Info::ProtectedDacl,
            sd.owner(),
            None,
            sd.dacl(),
            sd.sacl(),
        )?;
        check_private(handle, kind)
    }

    /// Keep private files in the user's local profile even if the config
    /// home was pointed at a shared drive.
    pub(super) fn root() -> io::Result<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(denied)?;
        if !base.is_absolute()
            || !matches!(
                base.components().next(),
                Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
            )
        {
            return Err(denied());
        }
        check_dir(&base)?;
        let root = base.join("alter-zero-agents");
        fs::create_dir_all(&root)?;
        check_dir(&root)?;
        Ok(root)
    }

    pub(super) fn check_dir(path: &Path) -> io::Result<()> {
        let meta = path.symlink_metadata()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(denied());
        }
        Ok(())
    }

    pub(super) fn registration(path: &Path) -> io::Result<Registration> {
        let mut file = fs::File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || meta.len() != 32
        {
            return Err(denied());
        }
        check_private(&file, SE_FILE_OBJECT)?;
        let mut secret = [0; 32];
        file.read_exact(&mut secret)?;
        Ok(secret)
    }

    fn pipe_name(path: &Path) -> io::Result<String> {
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(denied)?;
        Ok(format!(r"\\.\pipe\alter-zero-{id}"))
    }

    fn listen(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let mut pipe = ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .write_owner(true)
            .write_dac(true)
            .create(name)?;
        if first {
            protect(&mut pipe, SE_KERNEL_OBJECT)?;
        }
        Ok(pipe)
    }

    pub(super) fn bind(path: &Path) -> io::Result<(Server, Registration)> {
        let name = pipe_name(path)?;
        let listening = listen(&name, true)?;
        let secret = proof::random()?;
        // Exclusive until the file has its private descriptor and key.
        let dir = path.parent().ok_or_else(denied)?;
        let mut marker = tempfile::Builder::new().make_in(dir, |path| {
            fs::File::options()
                .create_new(true)
                .write(true)
                .access_mode(AccessRights::FileAllAccess.bits())
                .share_mode(0)
                .open(path)
        })?;
        protect(marker.as_file_mut(), SE_FILE_OBJECT)?;
        marker.write_all(&secret)?;
        marker.into_temp_path().persist_noclobber(path)?;
        Ok((Server { name, listening }, secret))
    }

    pub(super) async fn connect(path: &Path) -> io::Result<NamedPipeClient> {
        let secret = registration(path)?;
        let name = pipe_name(path)?;
        timeout(HANDSHAKE, async {
            // ClientOptions defaults to SECURITY_IDENTIFICATION, which
            // prevents a server from impersonating the visitor.
            loop {
                match ClientOptions::new().open(&name) {
                    Ok(mut client) => {
                        check_private(&client, SE_KERNEL_OBJECT)?;
                        proof::authenticate(&mut client, false, &secret).await?;
                        return Ok(client);
                    }
                    Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                        sleep(Duration::from_millis(5)).await;
                    }
                    Err(e) => {
                        if e.kind() == io::ErrorKind::NotFound {
                            unregister(path, &secret);
                        }
                        return Err(e);
                    }
                }
            }
        })
        .await?
    }

    pub(super) async fn accept(
        server: &mut Server,
        secret: &Registration,
    ) -> io::Result<NamedPipeServer> {
        let connected = server.listening.connect().await;
        // Keep the name claimed continuously, including while a visitor
        // proves its identity or after it disconnects during a handshake.
        let next = listen(&server.name, false).inspect_err(|_| {
            // If a replacement cannot be allocated, keep this instance
            // available for the next accept, without holding the visitor.
            let _ = server.listening.disconnect();
        })?;
        let mut stream = std::mem::replace(&mut server.listening, next);
        connected?;
        timeout(HANDSHAKE, proof::authenticate(&mut stream, true, secret)).await??;
        Ok(stream)
    }

    #[test]
    fn a_weaker_integrity_label_or_an_extra_reader_cannot_authenticate() {
        let descriptor = |s: &str| s.parse::<LocalBox<SecurityDescriptor>>().unwrap();
        let high = descriptor("D:P(A;;FA;;;SY)S:(ML;;NRNW;;;HI)");
        assert!(same_entry(high.sacl(), high.sacl()));
        for label in [
            "S:(ML;;NRNW;;;ME)",
            "S:(ML;;NW;;;HI)",
            "S:(ML;OIIO;NRNW;;;HI)",
        ] {
            assert!(!same_entry(descriptor(label).sacl(), high.sacl()));
        }
        let published = descriptor("D:P(A;;FA;;;SY)(A;;FR;;;WD)");
        assert!(!same_entry(published.dacl(), high.dacl()));
    }
}

#[cfg(windows)]
mod proof {
    use super::*;
    use ring::hmac;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    pub(super) fn random() -> io::Result<[u8; 32]> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(bytes)
    }

    /// The listener's secret stays in the user's profile. Each end proves
    /// possession over both fresh nonces, in owner/visitor order. A separate
    /// role byte prevents a peer from reflecting our own answer back to us.
    pub(super) async fn authenticate(
        stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
        owner: bool,
        secret: &[u8; 32],
    ) -> io::Result<()> {
        let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
        let mut challenge = [0; 65];
        let (first, second) = challenge[1..].split_at_mut(32);
        let (mine, peer) = if owner {
            (first, second)
        } else {
            (second, first)
        };
        mine.copy_from_slice(&random()?);
        stream.write_all(mine).await?;
        stream.read_exact(peer).await?;
        challenge[0] = u8::from(owner);
        stream
            .write_all(hmac::sign(&key, &challenge).as_ref())
            .await?;
        challenge[0] = u8::from(!owner);
        let mut answer = [0; 32];
        stream.read_exact(&mut answer).await?;
        hmac::verify(&key, &challenge, &answer).map_err(|_| denied())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[tokio::test]
        async fn only_opposite_roles_with_the_same_secret_can_authenticate() {
            for (owner, other_key, valid) in [(true, 1, true), (false, 1, false), (true, 2, false)]
            {
                let (mut a, mut b) = tokio::io::duplex(128);
                let key = [other_key; 32];
                let (left, right) = tokio::join!(
                    authenticate(&mut a, owner, &[1; 32]),
                    authenticate(&mut b, false, &key),
                );
                assert_eq!(left.is_ok(), valid);
                assert_eq!(right.is_ok(), valid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[tokio::test]
    async fn a_first_launch_can_register_before_any_config_file_was_written() {
        let home = tempfile::tempdir().unwrap();
        let fresh = home.path().join("new").join("config");
        let directory = Directory::for_home(&fresh).expect("fresh config home");
        let _listener = directory.bind(ID).unwrap();
        assert_eq!(Directory::for_home(&fresh).unwrap().list().unwrap(), [ID]);
        assert!(fs::read_dir(&fresh).unwrap().next().is_none());
        let file = fresh.join("file");
        fs::write(&file, "not a directory").unwrap();
        assert!(Directory::for_home(&file).is_err());
    }

    #[tokio::test]
    async fn two_terminals_share_a_duplex_stream_only_in_the_same_config_home() {
        let home = tempfile::tempdir().unwrap();
        let here = Directory::for_home(home.path()).unwrap();
        let alias = Directory::for_home(&home.path().join(".")).unwrap();
        let other = tempfile::tempdir().unwrap();
        let there = Directory::for_home(other.path()).unwrap();
        let mut listener = here.bind(ID).expect("a local listener");
        assert_eq!(alias.list().unwrap(), [ID]);
        assert!(there.list().unwrap().is_empty());
        assert!(there.connect(ID).await.is_err());
        assert!(here.bind(ID).is_err(), "the first listener keeps its name");
        for _ in 0..2 {
            let (mut server, mut visitor) =
                tokio::try_join!(listener.accept(), alias.connect(ID)).unwrap();
            visitor.write_all(b"key").await.unwrap();
            let mut key = [0; 3];
            server.read_exact(&mut key).await.unwrap();
            assert_eq!(&key, b"key");
            server.write_all(b"frame").await.unwrap();
            let mut frame = [0; 5];
            visitor.read_exact(&mut frame).await.unwrap();
            assert_eq!(&frame, b"frame");
        }
        drop(listener);
        assert!(alias.list().unwrap().is_empty());
        assert!(alias.connect(ID).await.is_err());
    }

    #[tokio::test]
    async fn only_a_fresh_lowercase_hex_id_can_name_an_endpoint() {
        let home = tempfile::tempdir().unwrap();
        let directory = Directory::for_home(home.path()).unwrap();
        for id in [
            "",
            "1",
            &ID.to_uppercase(),
            &ID.replace('f', "/"),
            "../attack",
            &"0".repeat(33),
        ] {
            assert_eq!(
                directory.bind(id).err().unwrap().kind(),
                io::ErrorKind::InvalidInput
            );
            assert_eq!(
                directory.connect(id).await.err().unwrap().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_config_home_longer_than_a_socket_path_can_be_shared_by_its_symlink() {
        let home = tempfile::tempdir().unwrap();
        let long = home.path().join("a".repeat(120));
        std::fs::create_dir(&long).unwrap();
        let alias = home.path().join("alias");
        std::os::unix::fs::symlink(&long, &alias).unwrap();
        let directory = Directory::for_home(&long).unwrap();
        let _listener = directory.bind(ID).expect("a short socket path");
        assert_eq!(Directory::for_home(&alias).unwrap().list().unwrap(), [ID]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_shared_or_symlinked_runtime_directory_is_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let home = tempfile::tempdir_in("/tmp").unwrap();
        let real = home.path().join("real");
        fs::create_dir(&real).unwrap();
        let mut directory = Directory {
            root: real.clone(),
            prefix: String::new(),
        };
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(directory.list().is_err());
        assert!(directory.bind(ID).is_err());
        fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
        directory.root = home.path().join("alias");
        symlink(&real, &directory.root).unwrap();
        assert!(directory.list().is_err());
        assert!(directory.bind(ID).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn neither_listing_nor_connecting_follows_a_link_or_touches_an_unrelated_file() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let home = tempfile::tempdir_in("/tmp").unwrap();
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let directory = Directory {
            root: home.path().to_owned(),
            prefix: String::new(),
        };
        let listener = directory.bind(ID).unwrap();
        let alias = "ffffffffffffffffffffffffffffffff";
        symlink(
            directory.endpoint(ID).unwrap(),
            directory.endpoint(alias).unwrap(),
        )
        .unwrap();
        assert_eq!(directory.list().unwrap(), [ID]);
        assert!(directory.connect(alias).await.is_err());
        let path = directory.endpoint(ID).unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&path, "unrelated").unwrap();
        assert!(directory.list().unwrap().is_empty());
        assert!(directory.connect(ID).await.is_err());
        drop(listener);
        assert_eq!(fs::read_to_string(path).unwrap(), "unrelated");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_probe_removes_the_socket_left_by_a_dead_listener() {
        let home = tempfile::tempdir().unwrap();
        let directory = Directory::for_home(home.path()).unwrap();
        let path = directory.endpoint(ID).unwrap();
        drop(tokio::net::UnixListener::bind(&path).unwrap());
        assert!(directory.connect(ID).await.is_err());
        assert!(!path.exists());
    }

    #[cfg(windows)]
    #[test]
    fn an_ordinary_file_cannot_claim_to_be_an_authenticated_registration() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(ID);
        fs::write(&path, [7; 32]).unwrap();
        assert!(platform::registration(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), [7; 32]);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn failed_pipe_authentication_does_not_take_down_the_listener() {
        let home = tempfile::tempdir().unwrap();
        let directory = Directory::for_home(home.path()).unwrap();
        let mut owner = directory.bind(ID).unwrap();
        let path = directory.endpoint(ID).unwrap();
        let key = fs::read(&path).unwrap();
        let mut wrong = key.clone();
        wrong[0] ^= 1;
        fs::write(&path, &wrong).unwrap();
        let (a, b) = tokio::join!(owner.accept(), directory.connect(ID));
        assert!(a.is_err() && b.is_err());
        assert_eq!(directory.list().unwrap(), [ID]);
        fs::write(&path, key).unwrap();
        drop(tokio::try_join!(owner.accept(), directory.connect(ID)).unwrap());
        fs::write(&path, wrong).unwrap();
        drop(owner);
        // A replaced marker survived the original owner's Drop. A probe
        // finds that its pipe has gone and reaps it.
        assert!(path.exists());
        assert!(directory.connect(ID).await.is_err());
        assert!(!path.exists());
    }
}
