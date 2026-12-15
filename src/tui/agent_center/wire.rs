//! Local session discovery, attach and duplex I/O (`docs/sessions/agent-center.md`).
//!
//! No terminal bytes, filenames to resume or commands to execute. Keys and
//! pastes take the same path as terminal input. A frame is self-contained,
//! so a slow display can skip frames without missing part of the chat.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use alter_zero::app::LiveSession;
use alter_zero::term::shared::SharedFrame;
use ratatui::crossterm::event::KeyEvent;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::local::{Directory, Listener};

const HELLO: &[u8] = b"alter-zero/agents/1\n";
const DISCOVERY_WAIT: Duration = Duration::from_secs(1);
const HANDSHAKE: Duration = Duration::from_secs(5);
const MAX_HELLO: usize = 16 * 1024;
const MAX_PACKET: usize = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
enum Request {
    Inspect,
    Attach {
        conversation: String,
        size: (u16, u16),
    },
}

#[derive(Serialize, Deserialize)]
pub(super) enum Input {
    Key(KeyEvent),
    Paste(String),
    Resize(u16, u16),
    Back,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Update {
    Screen {
        conversation: String,
        title: String,
        frame: SharedFrame,
    },
    Center,
}

/// Requests arriving at the *owner*, never at the chat it might be visiting.
pub(super) enum Incoming {
    Inspect(oneshot::Sender<Option<LiveSession>>),
    Join(u64, String, Viewer),
    Input(u64, Input),
    Leave(u64),
}

/// The owner holds this end. Pixels are replaceable, control is reliable.
pub(super) struct Viewer {
    pub size: (u16, u16),
    screen: watch::Sender<Option<Arc<Vec<u8>>>>,
    center: mpsc::Sender<()>,
    pub paused: bool,
}

impl Viewer {
    pub fn open_center(&mut self) {
        self.paused = true;
        let _ = self.center.try_send(());
    }

    pub fn show(&self, frame: Arc<Vec<u8>>) {
        self.screen.send_replace(Some(frame));
    }
}

/// One serialized frame for every terminal looking at this screen.
pub(super) fn screen(
    conversation: &str,
    title: String,
    frame: SharedFrame,
) -> io::Result<Arc<Vec<u8>>> {
    encode(&Update::Screen {
        conversation: conversation.to_owned(),
        title,
        frame,
    })
    .map(Arc::new)
}

fn encode(packet: &impl Serialize) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(packet)?;
    if bytes.len() > MAX_PACKET {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session packet too large",
        ));
    }
    Ok(bytes)
}

async fn write(out: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    out.write_u32(bytes.len() as u32).await?;
    out.write_all(bytes).await
}

async fn read<T: DeserializeOwned>(
    input: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    let len = input.read_u32().await? as usize;
    if len == 0 || len > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid session packet length",
        ));
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

async fn request(
    dir: &Directory,
    id: &str,
    request: Request,
) -> io::Result<impl AsyncRead + AsyncWrite + Unpin + Send + 'static + use<>> {
    let mut stream = dir.connect(id).await?;
    stream.write_all(HELLO).await?;
    write(&mut stream, &encode(&request)?).await?;
    Ok(stream)
}

async fn inspect(dir: Directory, id: String) -> Option<LiveSession> {
    let mut stream = request(&dir, &id, Request::Inspect).await.ok()?;
    let card: Option<LiveSession> = read(&mut stream, MAX_HELLO).await.ok()?;
    card.filter(|card| card.id == id)
}

/// A directory entry alone proves nothing. Probe a bounded number together,
/// drop dead sockets and incompatible versions, and keep the listing private.
pub(super) async fn discover(dir: Directory, home: String) -> io::Result<Vec<LiveSession>> {
    let listing = dir.clone();
    let ids = tokio::task::spawn_blocking(move || listing.list()).await??;
    let mut probes = JoinSet::new();
    let mut cards = Vec::new();
    let mut ids = ids.into_iter().filter(|id| *id != home);
    loop {
        for id in ids.by_ref().take(12 - probes.len()) {
            probes.spawn(timeout(DISCOVERY_WAIT, inspect(dir.clone(), id)));
        }
        let Some(probe) = probes.join_next().await else {
            break;
        };
        if let Ok(Ok(Some(card))) = probe {
            cards.push(card);
        }
    }
    Ok(cards)
}

pub(super) async fn serve(mut listener: Listener, tx: mpsc::Sender<Incoming>) {
    let mut connections = JoinSet::new();
    let mut serial = 0_u64;
    loop {
        // The accept owns any platform-specific handshake until completion.
        let stream = match listener.accept().await {
            Ok(stream) => stream,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        while connections.try_join_next().is_some() {}
        if connections.len() < 64 {
            serial = serial.wrapping_add(1);
            connections.spawn(serve_one(stream, serial, tx.clone()));
        }
    }
}

async fn serve_one(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    id: u64,
    tx: mpsc::Sender<Incoming>,
) -> io::Result<()> {
    let request = timeout(HANDSHAKE, async {
        let mut hello = [0; HELLO.len()];
        stream.read_exact(&mut hello).await?;
        if hello != HELLO {
            return Err(io::Error::other("incompatible session protocol"));
        }
        read(&mut stream, MAX_HELLO).await
    })
    .await??;
    let Request::Attach { conversation, size } = request else {
        let (reply, answer) = oneshot::channel();
        tx.send(Incoming::Inspect(reply))
            .await
            .map_err(io::Error::other)?;
        let card = answer.await.map_err(io::Error::other)?;
        return write(&mut stream, &encode(&card)?).await;
    };
    let (screen, frames) = watch::channel(None);
    let (center, commands) = mpsc::channel(1);
    let viewer = Viewer {
        size,
        screen,
        center,
        paused: false,
    };
    tx.send(Incoming::Join(id, conversation, viewer))
        .await
        .map_err(io::Error::other)?;

    // Race the *loops*. Racing a read_exact against every frame would drop
    // a partial read and parse the next packet at the wrong byte.
    let (mut reader, mut writer) = tokio::io::split(stream);
    tokio::select! {
        _ = async {
            // None is an orderly detach. By the time it reaches us, all
            // earlier keys have entered the owner's event queue.
            while let Ok(Some(input)) = read(&mut reader, MAX_PACKET).await {
                if tx.send(Incoming::Input(id, input)).await.is_err() {
                    break;
                }
            }
        } => {}
        _ = publish(&mut writer, commands, frames) => {}
    }
    let _ = tx.send(Incoming::Leave(id)).await;
    Ok(())
}

async fn publish(
    writer: &mut (impl AsyncWrite + Unpin),
    mut commands: mpsc::Receiver<()>,
    mut frames: watch::Receiver<Option<Arc<Vec<u8>>>>,
) -> io::Result<()> {
    loop {
        let bytes = tokio::select! {
            command = commands.recv() => {
                command.ok_or_else(|| io::Error::other("session closed"))?;
                Arc::new(encode(&Update::Center)?)
            }
            changed = frames.changed() => {
                changed.map_err(io::Error::other)?;
                let Some(bytes) = frames.borrow_and_update().clone() else { continue };
                bytes
            }
        };
        timeout(HANDSHAKE, write(writer, &bytes)).await??;
    }
}

/// The visiting terminal keeps its last complete screen under the picker.
pub(super) struct Visit {
    pub session: LiveSession,
    pub frame: SharedFrame,
    /// Only a picker requested by the owner needs an acknowledgement.
    pub remote_picker: bool,
    pub updates: mpsc::Receiver<Update>,
    keys: mpsc::Sender<Input>,
}

impl Visit {
    /// Only the keyboard writes to this queue. If a burst fills it, let
    /// the event loop wait for a slot without borrowing the display.
    pub fn full_queue(&self) -> Option<mpsc::Sender<Input>> {
        (self.keys.capacity() == 0).then(|| self.keys.clone())
    }

    /// The keyboard has a slot. A closed writer ends the visit visibly.
    pub fn send(&self, key: Input) -> bool {
        self.keys.try_send(key).is_ok()
    }

    pub async fn start(dir: Directory, card: LiveSession, size: (u16, u16)) -> io::Result<Self> {
        timeout(HANDSHAKE, Self::connect(dir, card, size)).await?
    }

    async fn connect(dir: Directory, card: LiveSession, size: (u16, u16)) -> io::Result<Self> {
        let req = Request::Attach {
            conversation: card.conversation.clone(),
            size,
        };
        let mut stream = request(&dir, &card.id, req).await?;
        let Update::Screen {
            conversation,
            title,
            frame,
        } = read(&mut stream, MAX_PACKET).await?
        else {
            return Err(io::Error::other("missing initial screen"));
        };
        if conversation != card.conversation {
            return Err(io::Error::other("session changed during attachment"));
        }
        let mut session = card;
        session.title = title;
        let (keys, mut input) = mpsc::channel::<Input>(1024);
        let (display, updates) = mpsc::channel(1);
        // Dropping the last sender closes the input queue. Let the write
        // loop flush keys already accepted from the keyboard before it
        // ends the connection. Aborting on detach loses a final Enter.
        tokio::spawn(async move {
            let (mut reader, mut writer) = tokio::io::split(stream);
            tokio::select! {
                _ = async {
                    while let Ok(update) = read(&mut reader, MAX_PACKET).await {
                        // A departing display may close while the last
                        // keys are still travelling in the other direction.
                        let _ = display.send(update).await;
                    }
                } => {}
                _ = async {
                    loop {
                        let key = input.recv().await;
                        let Ok(bytes) = encode(&key) else { break };
                        if !matches!(timeout(HANDSHAKE, write(&mut writer, &bytes)).await, Ok(Ok(()))) {
                            break;
                        }
                        if key.is_none() {
                            // Keep consuming frames until the server closes.
                            // Dropping the stream here can break a concurrent
                            // write and cancel the owner's last queued key.
                            tokio::time::sleep(HANDSHAKE).await;
                            break;
                        }
                    }
                } => {}
            }
        });
        Ok(Self {
            session,
            frame,
            remote_picker: false,
            updates,
            keys,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::layout::Rect;
    use std::path::Path;
    use tokio::io::duplex;

    #[tokio::test]
    async fn invalid_headers_and_oversize_requests_never_reach_the_owner() {
        for (hello, len) in [
            (vec![0; HELLO.len()], 1),
            (HELLO.to_vec(), 0),
            (HELLO.to_vec(), MAX_HELLO + 1),
        ] {
            let (mut client, server) = duplex(1024);
            let (tx, mut rx) = mpsc::channel(1);
            client.write_all(&hello).await.unwrap();
            client.write_u32(len as u32).await.unwrap();
            drop(client);
            assert!(serve_one(server, 1, tx).await.is_err());
            assert!(rx.recv().await.is_none());
        }
    }

    #[tokio::test]
    async fn a_fragmented_paste_survives_intervening_screen_updates_and_control_requests() {
        let (mut client, server) = duplex(1024);
        let (tx, mut rx) = mpsc::channel(4);
        let task = tokio::spawn(serve_one(server, 7, tx));
        client.write_all(HELLO).await.unwrap();
        let attach = Request::Attach {
            conversation: "original".into(),
            size: (80, 24),
        };
        write(&mut client, &encode(&attach).unwrap()).await.unwrap();
        let Some(Incoming::Join(7, conversation, mut viewer)) = rx.recv().await else {
            panic!("missing attachment")
        };
        assert_eq!(conversation, "original");
        assert_eq!(viewer.size, (80, 24));
        let paste = "α🙂\nnext line";
        let bytes = encode(&Input::Paste(paste.into())).unwrap();
        client.write_u32(bytes.len() as u32).await.unwrap();
        client.write_all(&bytes[..4]).await.unwrap();
        let buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        for title in ["stale", "current"] {
            let frame = SharedFrame::capture(&buf, Some((3, 9)), Path::new("/"));
            viewer.show(screen("original", title.into(), frame).unwrap());
        }
        let Update::Screen {
            conversation,
            title,
            frame,
        } = read(&mut client, MAX_PACKET).await.unwrap()
        else {
            panic!("missing screen")
        };
        assert_eq!(conversation, "original");
        assert_eq!(title, "current");
        assert_eq!(frame.size(), (80, 24));
        viewer.open_center();
        assert!(matches!(
            read::<Update>(&mut client, MAX_PACKET).await.unwrap(),
            Update::Center
        ));
        client.write_all(&bytes[4..]).await.unwrap();
        let key = KeyEvent::new(KeyCode::Char('界'), KeyModifiers::SHIFT);
        write(&mut client, &encode(&Input::Key(key)).unwrap())
            .await
            .unwrap();
        assert!(
            matches!(rx.recv().await, Some(Incoming::Input(7,Input::Paste(text))) if text==paste)
        );
        assert!(matches!(rx.recv().await, Some(Incoming::Input(7,Input::Key(got))) if got==key));
        drop(client);
        assert!(matches!(rx.recv().await, Some(Incoming::Leave(7))));
        task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn inspection_can_decline_to_expose_a_read_only_chat() {
        let (mut client, server) = duplex(1024);
        let (tx, mut rx) = mpsc::channel(1);
        let task = tokio::spawn(serve_one(server, 1, tx));
        client.write_all(HELLO).await.unwrap();
        write(&mut client, &encode(&Request::Inspect).unwrap())
            .await
            .unwrap();
        let Some(Incoming::Inspect(reply)) = rx.recv().await else {
            panic!("expected inspection")
        };
        assert!(reply.send(None).is_ok());
        assert!(
            read::<Option<LiveSession>>(&mut client, MAX_HELLO)
                .await
                .unwrap()
                .is_none()
        );
        task.await.unwrap().unwrap();
        assert!(rx.recv().await.is_none());
    }

    #[tokio::test]
    async fn switching_terminals_flushes_input_already_accepted_from_the_keyboard() {
        let home = tempfile::tempdir().unwrap();
        let dir = Directory::for_home(home.path()).unwrap();
        let id = "1".repeat(32);
        let mut listener = dir.bind(&id).unwrap();
        let card = LiveSession {
            id,
            title: String::new(),
            project: String::new(),
            cwd: String::new(),
            branch: None,
            model: String::new(),
            prompt: String::new(),
            activity: String::new(),
            status: alter_zero::app::LiveStatus::Ready,
            conversation: "ours".into(),
        };
        let (tx, mut rx) = mpsc::channel(1);
        let server = tokio::spawn(async move {
            let peer = listener.accept().await.unwrap();
            serve_one(peer, 1, tx).await.unwrap();
        });
        let visit = tokio::spawn(Visit::start(dir, card, (80, 24)));
        let Some(Incoming::Join(1, _, viewer)) = rx.recv().await else {
            panic!("missing visitor")
        };
        let buf = Buffer::empty(Rect::new(0, 0, 80, 24));
        viewer.show(
            screen(
                "ours",
                String::new(),
                SharedFrame::capture(&buf, None, home.path()),
            )
            .unwrap(),
        );
        let visit = visit.await.unwrap().unwrap();
        let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert!(visit.send(Input::Paste("please run".into())));
        assert!(visit.send(Input::Key(key)));
        // No intervening yield. The user immediately pressed Ctrl+G, h.
        let mut updates = visit.updates;
        drop(visit.keys);
        // While the owner is busy the paste fills the queue. An output
        // frame must not break the connection and cancel the final Enter.
        while rx.is_empty() {
            tokio::task::yield_now().await;
        }
        viewer.show(
            screen(
                "ours",
                "busy".into(),
                SharedFrame::capture(&buf, None, home.path()),
            )
            .unwrap(),
        );
        assert!(
            matches!(updates.recv().await, Some(Update::Screen {title, ..}) if title == "busy")
        );
        drop(updates);
        assert!(
            matches!(rx.recv().await,Some(Incoming::Input(1,Input::Paste(text))) if text=="please run")
        );
        assert!(matches!(rx.recv().await,Some(Incoming::Input(1,Input::Key(got))) if got==key));
        assert!(matches!(rx.recv().await, Some(Incoming::Leave(1))));
        server.await.unwrap();
    }
}
