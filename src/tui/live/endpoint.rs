//! Names and access checks for live terminals (`docs/sessions/command-center.md`).
//! The entries here identify processes, never rollouts. An empty conversation
//! has a listener and a /clear keeps it. Nothing in a chat is written here.

use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub(super) use platform::{Listener, connect};

/// A short private name even with a long config path. Keep the spelling
/// stable before and after creation of the first sessions directory.
#[derive(Clone)]
pub(super) struct Directory {
    dir: PathBuf,
    prefix: String,
}

impl Directory {
    pub(super) fn new(sessions: &Path) -> io::Result<Self> {
        let root = std::path::absolute(sessions)?;
        let digest = format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()));
        Ok(Self {
            dir: platform::directory()?,
            prefix: format!("v1-{}-", &digest[..24]),
        })
    }

    pub(super) fn path(&self, id: &str) -> io::Result<PathBuf> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok(self.dir.join(format!("{}{id}", self.prefix)))
    }

    pub(super) fn instances(&self, own: &str) -> io::Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in std::fs::read_dir(&self.dir)?.flatten() {
            let name = entry.file_name();
            if let Some(id) = name.to_str().and_then(|s| s.strip_prefix(&self.prefix))
                && id != own
                && self.path(id).is_ok()
            {
                ids.push(id.to_owned());
            }
        }
        Ok(ids)
    }
}

/// Only the instance that successfully bound this fresh name owns it.
pub(super) struct Registration(pub(super) PathBuf);

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
mod platform {
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    use rustix::process::geteuid;
    use tokio::net::{UnixListener, UnixStream};

    pub(super) fn socket_dir(uid: u32) -> PathBuf {
        // sockaddr_un has only 103 pathname bytes on macOS. TMPDIR can be
        // longer by itself and differs between terminals. Keep this away
        // from the scratchpad's /tmp/alter-zero-{uid} with its normal umask.
        PathBuf::from(format!("/tmp/alter-zero-live-{uid}"))
    }

    pub(super) fn directory() -> io::Result<PathBuf> {
        let dir = socket_dir(geteuid().as_raw());
        private_dir(&dir)?;
        Ok(dir)
    }

    pub(super) fn private_dir(dir: &Path) -> io::Result<()> {
        match std::fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let stat = dir.symlink_metadata()?;
        if !stat.is_dir() || stat.uid() != geteuid().as_raw() || stat.mode() & 0o077 != 0 {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Ok(())
    }

    pub(in super::super) struct Listener(UnixListener);

    impl Listener {
        pub(in super::super) fn bind(path: &Path) -> io::Result<Self> {
            let listener = UnixListener::bind(path)?;
            if let Err(err) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            {
                let _ = std::fs::remove_file(path);
                return Err(err);
            }
            Ok(Self(listener))
        }

        pub(in super::super) async fn accept(&mut self) -> io::Result<UnixStream> {
            let (stream, _) = self.0.accept().await?;
            same_user(stream)
        }
    }

    fn same_user(socket: UnixStream) -> io::Result<UnixStream> {
        if socket.peer_cred()?.uid() == geteuid().as_raw() {
            Ok(socket)
        } else {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
    }

    pub(in super::super) async fn connect(path: &Path) -> io::Result<UnixStream> {
        let stat = path.symlink_metadata()?;
        if !stat.file_type().is_socket() || stat.uid() != geteuid().as_raw() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        match UnixStream::connect(path).await {
            Ok(socket) => same_user(socket),
            Err(err) => {
                // A terminal hangup can skip Drop. Names are random and
                // never reused. Only a refused socket is known to be dead.
                if err.kind() == io::ErrorKind::ConnectionRefused {
                    let _ = std::fs::remove_file(path);
                }
                Err(err)
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::fs::{File, TryLockError};
    use std::io;
    use std::path::{Path, PathBuf};

    use sha2::{Digest, Sha256};
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    pub(super) fn directory() -> io::Result<PathBuf> {
        // Use the user's local profile, even if the sessions root is on a
        // shared drive. The empty markers inherit the profile's ACL.
        let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?)
            .join("alter-zero")
            .join("live");
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn pipe_name(path: &Path) -> String {
        // The pipe namespace can be enumerated. Keep the random instance
        // id required in the handshake private to the marker directory.
        let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
        format!(r"\\.\pipe\alter-zero-{hash:x}")
    }

    pub(in super::super) struct Listener {
        name: String,
        next: NamedPipeServer,
        _marker: File,
    }

    impl Listener {
        pub(in super::super) fn bind(path: &Path) -> io::Result<Self> {
            let name = pipe_name(path);
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(&name)?;
            // Make the marker discoverable only after taking the lock.
            // A simultaneous scan would otherwise remove it as stale.
            let temp =
                tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
            temp.as_file().try_lock()?;
            let marker = temp.persist_noclobber(path).map_err(|e| e.error)?;
            Ok(Self {
                name,
                next,
                _marker: marker,
            })
        }

        pub(in super::super) async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            self.next.connect().await?;
            let next = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&self.name)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }

    pub(in super::super) async fn connect(path: &Path) -> io::Result<NamedPipeClient> {
        if !path.symlink_metadata()?.is_file() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let marker = File::open(path)?;
        match marker.try_lock() {
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(err)) => return Err(err),
            Ok(()) => {
                drop(marker);
                let _ = std::fs::remove_file(path);
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
        }
        let name = pipe_name(path);
        loop {
            match ClientOptions::new().open(&name) {
                // ERROR_PIPE_BUSY: another client arrived between two
                // listener instances. The handshake bounds this retry.
                Err(err) if err.raw_os_error() == Some(231) => {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                result => return result,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_are_scoped_and_a_peer_cannot_supply_a_path() {
        let test = tempfile::tempdir().unwrap();
        let mut dir = Directory::new(test.path()).unwrap();
        dir.dir = test.path().to_owned();
        let mut other = Directory::new(&test.path().join("other")).unwrap();
        other.dir = dir.dir.clone();
        let own = "1".repeat(32);
        let peer = "2".repeat(32);
        assert!(dir.path("../outside").is_err());
        assert!(dir.path(&"/".repeat(32)).is_err());
        for path in [dir.path(&own), dir.path(&peer), other.path(&peer)] {
            std::fs::File::create_new(path.unwrap()).unwrap();
        }
        assert_eq!(dir.instances(&own).unwrap(), [peer]);
    }

    #[cfg(unix)]
    #[test]
    fn socket_names_fit_on_macos_and_are_separate_from_the_scratchpad() {
        let uid = u32::MAX;
        let root = platform::socket_dir(uid);
        let scratch = alter_zero::scratchpad::session_root(Path::new("/tmp"), uid, "example");
        assert!(!scratch.starts_with(&root));
        let mut dir = Directory::new(&scratch).unwrap();
        dir.dir = root;
        let path = dir.path(&"0".repeat(32)).unwrap();
        assert!(path.as_os_str().len() <= 103);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn refuse_shared_directories_symlinks_and_non_sockets() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let test = tempfile::tempdir().unwrap();
        let dir = test.path().join("private");
        platform::private_dir(&dir).unwrap();
        let link = test.path().join("link");
        symlink(&dir, &link).unwrap();
        assert!(platform::private_dir(&link).is_err());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(platform::private_dir(&dir).is_err());
        let file = test.path().join("regular");
        std::fs::write(&file, "keep").unwrap();
        assert!(connect(&file).await.is_err());
        assert!(file.exists());
    }
}
