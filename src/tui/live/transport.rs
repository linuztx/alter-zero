//! The command center's local protocol (`docs/sessions/command-center.md`).
//!
//! One connection asks for a row or attaches to the session. Each direction
//! has a single reader and writer. In particular, receiving a key must never
//! cancel a half-read frame. Inputs are ordered. Screen snapshots replace
//! each other when a viewer falls behind, as in the herdr reporter's outbox.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ratatui::crossterm::event::{Event, KeyEvent, KeyEventKind};
use ratatui::layout::Rect;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use alter_zero::command_center::LiveSession;
use alter_zero::images::FontSize;
use alter_zero::term::SharedFrame;

use super::endpoint::{self, Directory, Listener, Registration};

const HANDSHAKE: Duration = Duration::from_secs(3);
const PROBE: Duration = Duration::from_millis(750);
const REFRESH: Duration = Duration::from_secs(1);
const WRITE_LIMIT: Duration = Duration::from_secs(10);
const MAX_PACKET: usize = 8 * 1024 * 1024;
pub(super) const MAX_PASTE: usize = MAX_PACKET;
const MAX_ROW: usize = 32 * 1024;
const MAX_HELLO: usize = 512;
const MAX_CONNECTIONS: usize = 48;

/// A peer's terminal size must never drive an unbounded Buffer allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::tui) struct Size(pub u16, pub u16);

impl Size {
    fn checked(self) -> io::Result<Self> {
        let Self(w, h) = self;
        if w == 0 || h == 0 || w > 4096 || h > 4096 || u32::from(w) * u32::from(h) > 128 * 1024 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(self)
    }

    pub(super) fn area(self) -> Rect {
        Rect::new(0, 0, self.0, self.1)
    }
}

#[derive(Serialize, Deserialize)]
struct Hello {
    target: String,
    /// A probe has no size and observes only the listing row.
    attach: Option<Size>,
    /// None for a terminal without an image protocol.
    font: Option<FontSize>,
}

/// The marker after the last event lets the owner drain all input before
/// the viewer closes its read half. A repaint can otherwise race a close
/// and cancel an earlier key still waiting for space on the event channel.
#[derive(Serialize, Deserialize)]
enum Keyboard {
    Key(KeyEvent),
    Resize(Size),
    /// Raw UTF-8 follows the header. JSON escaping must neither inflate a
    /// paste nor make the limit depend on what characters were copied.
    Paste(usize),
    Detach,
}

#[derive(Serialize, Deserialize)]
pub(in crate::tui) struct Screen {
    pub row: LiveSession,
    pub frame: SharedFrame,
    /// Only visible while an inline page extends above this viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_offset: Option<usize>,
    /// An empty-composer Left or /agents belongs to its originating viewer.
    /// A counter survives the coalescing of intermediate screen frames.
    pub opens: u64,
    /// Keys that may have opened the center, handled so far. Following
    /// keys wait for this answer, even when nothing visible changed.
    pub decisions: u64,
}

pub(in crate::tui) type Outbox = watch::Sender<Option<Arc<Screen>>>;

/// Events addressed either to our home chat (by an incoming connection),
/// or to our local display (by a discovery pass or an outbound connection).
pub(in crate::tui) enum Notice {
    Probe(oneshot::Sender<Option<LiveSession>>),
    Attach {
        peer: u64,
        size: Size,
        font: Option<FontSize>,
        outbox: Outbox,
    },
    Input(u64, Event),
    Left(u64),
    Rows(u64, Vec<LiveSession>),
    Frame(u64, Box<Screen>, oneshot::Sender<()>),
    Ended(u64),
}

/// Only the listener and an open picker need a background task that lives
/// until explicitly cancelled. No interval runs when the picker is closed.
pub(super) struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct Host {
    pub id: String,
    pub events: mpsc::Receiver<Notice>,
    directory: Directory,
    tx: mpsc::Sender<Notice>,
    _listener: Task,
    _registration: Registration,
}

impl Host {
    pub fn start(sessions: &Path) -> io::Result<Self> {
        let directory = Directory::new(sessions)?;
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| io::Error::other("No session id"))?;
        let id = format!("{:032x}", u128::from_be_bytes(random));
        let path = directory.path(&id)?;
        let listener = Listener::bind(&path)?;
        let (tx, events) = mpsc::channel(64);
        let task = tokio::spawn(listen(listener, id.clone(), tx.clone()));
        Ok(Self {
            id,
            events,
            directory,
            tx,
            _listener: Task(task),
            _registration: Registration(path),
        })
    }

    pub fn discover(&self, round: u64) -> Task {
        let dir = self.directory.clone();
        let own = self.id.clone();
        let tx = self.tx.clone();
        Task(tokio::spawn(async move {
            loop {
                let rows = discover(&dir, &own).await;
                if tx.send(Notice::Rows(round, rows)).await.is_err() {
                    break;
                }
                tokio::time::sleep(REFRESH).await;
            }
        }))
    }

    pub fn attach(
        &self,
        id: &str,
        round: u64,
        size: Size,
        font: Option<FontSize>,
    ) -> io::Result<mpsc::Sender<Event>> {
        let path = self.directory.path(id)?;
        let id = id.to_owned();
        let tx = self.tx.clone();
        // Dropping this sender on a switch lets the writer drain keys already
        // accepted for this particular owner before closing its connection.
        let (send, keys) = mpsc::channel(1024);
        tokio::spawn(async move {
            let _ = attach(path, id, size, font, round, keys, &tx).await;
            let _ = tx.send(Notice::Ended(round)).await;
        });
        Ok(send)
    }
}

async fn listen(mut listener: Listener, id: String, tx: mpsc::Sender<Notice>) {
    let mut connections = JoinSet::new();
    let mut next = 0;
    loop {
        tokio::select! {
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            result = listener.accept() => match result {
                Ok(stream) if connections.len() < MAX_CONNECTIONS => {
                    next += 1;
                    connections.spawn(serve(stream, id.clone(), next, tx.clone()));
                }
                Ok(_) => {}
                // Resource exhaustion (file descriptors, pipe instances)
                // shouldn't turn the listener into a busy loop.
                Err(_) => tokio::time::sleep(Duration::from_millis(250)).await,
            },
        }
    }
}

async fn serve(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    own: String,
    peer: u64,
    tx: mpsc::Sender<Notice>,
) -> io::Result<()> {
    let hello: Hello = timeout(HANDSHAKE, read(&mut stream, MAX_HELLO)).await??;
    if hello.target != own {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let Some(size) = hello.attach else {
        let (send, receive) = oneshot::channel();
        if tx.send(Notice::Probe(send)).await.is_ok()
            && let Ok(row) = receive.await
        {
            write(&mut stream, &row).await?;
        }
        return Ok(());
    };

    let size = size.checked()?;
    if matches!(hello.font, Some((0, _) | (_, 0))) {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let (outbox, mut frames) = watch::channel(None);
    if tx
        .send(Notice::Attach {
            peer,
            size,
            font: hello.font,
            outbox,
        })
        .await
        .is_err()
    {
        return Ok(());
    }
    let (mut input, mut output) = tokio::io::split(stream);
    let receive = async {
        while let Some(event) = read_key(&mut input).await? {
            if tx.send(Notice::Input(peer, event)).await.is_err() {
                break;
            }
        }
        Ok::<_, io::Error>(())
    };
    let send = async {
        while frames.changed().await.is_ok() {
            let frame = frames.borrow_and_update().clone();
            if let Some(screen) = frame {
                write(&mut output, screen.as_ref()).await?;
            }
        }
        Ok(())
    };
    let result = tokio::select! {
        end = receive => end,
        end = send => end,
    };
    let _ = tx.send(Notice::Left(peer)).await;
    result
}

async fn discover(dir: &Directory, own: &str) -> Vec<LiveSession> {
    let scan = dir.clone();
    let me = own.to_owned();
    let Ok(Ok(ids)) = tokio::task::spawn_blocking(move || scan.instances(&me)).await else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut probes = JoinSet::new();
    let mut ids = ids.into_iter();
    loop {
        while probes.len() < 16 {
            let Some(id) = ids.next() else { break };
            let Ok(path) = dir.path(&id) else { continue };
            probes.spawn(async move {
                let probe = async {
                    let mut stream = endpoint::connect(&path).await?;
                    let hello = Hello {
                        target: id.clone(),
                        attach: None,
                        font: None,
                    };
                    write(&mut stream, &hello).await?;
                    let row: Option<LiveSession> = read(&mut stream, MAX_ROW).await?;
                    Ok::<_, io::Error>(row.filter(|r| r.id == id))
                };
                timeout(PROBE, probe).await.ok()?.ok()?
            });
        }
        match probes.join_next().await {
            None => break,
            Some(Ok(Some(row))) => rows.push(row),
            _ => {}
        }
    }
    rows
}

async fn attach(
    path: PathBuf,
    id: String,
    size: Size,
    font: Option<FontSize>,
    round: u64,
    mut keys: mpsc::Receiver<Event>,
    tx: &mpsc::Sender<Notice>,
) -> io::Result<()> {
    let (stream, first) = timeout(HANDSHAKE, async {
        let mut stream = endpoint::connect(&path).await?;
        write(
            &mut stream,
            &Hello {
                target: id.clone(),
                attach: Some(size.checked()?),
                font,
            },
        )
        .await?;
        let first = read(&mut stream, MAX_PACKET).await?;
        Ok::<_, io::Error>((stream, first))
    })
    .await??;
    let (mut input, mut output) = tokio::io::split(stream);
    let receive = async {
        let mut frame: Box<Screen> = first;
        loop {
            if frame.row.id != id {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            // One pending frame at this terminal. If a paint is expensive
            // (image decode, for example), the owner coalesces the rest.
            let (done, painted) = oneshot::channel();
            if tx.send(Notice::Frame(round, frame, done)).await.is_err() || painted.await.is_err() {
                return Ok(());
            }
            frame = read(&mut input, MAX_PACKET).await?;
        }
    };
    let send = async {
        while let Some(event) = keys.recv().await {
            write_key(&mut output, &event).await?;
        }
        write(&mut output, &Keyboard::Detach).await
    };
    tokio::pin!(receive);
    tokio::select! {
        end = &mut receive => end,
        end = send => {
            end?;
            // Continue draining frames, including a final in-progress
            // repaint. The owner closes when it sees the ordered detach.
            timeout(WRITE_LIMIT, receive).await?
        }
    }
}

async fn write_key(output: &mut (impl AsyncWrite + Unpin), event: &Event) -> io::Result<()> {
    match event {
        Event::Key(key) => write(output, &Keyboard::Key(*key)).await,
        Event::Resize(w, h) => write(output, &Keyboard::Resize(Size(*w, *h))).await,
        Event::Paste(text) if text.len() <= MAX_PASTE => {
            write(output, &Keyboard::Paste(text.len())).await?;
            timeout(WRITE_LIMIT, output.write_all(text.as_bytes())).await?
        }
        _ => Err(io::Error::from(io::ErrorKind::InvalidInput)),
    }
}

async fn read_key(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<Event>> {
    match read(input, MAX_HELLO).await? {
        Keyboard::Key(key) if key.kind == KeyEventKind::Press => Ok(Some(Event::Key(key))),
        Keyboard::Resize(size) => {
            let Size(w, h) = size.checked()?;
            Ok(Some(Event::Resize(w, h)))
        }
        Keyboard::Paste(len) if len <= MAX_PASTE => {
            let data = read_bytes(input, len).await?;
            let text = String::from_utf8(data).map_err(|_| io::ErrorKind::InvalidData)?;
            Ok(Some(Event::Paste(text)))
        }
        Keyboard::Detach => Ok(None),
        _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
    }
}

async fn read<T: DeserializeOwned>(
    input: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    let len = input.read_u32().await? as usize;
    if len == 0 || len > limit {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let data = read_bytes(input, len).await?;
    Ok(serde_json::from_slice(&data)?)
}

async fn read_bytes(input: &mut (impl AsyncRead + Unpin), len: usize) -> io::Result<Vec<u8>> {
    // An idle connection may wait for the first length word forever.
    // After that a slow writer does not get to pin a length-sized buffer
    // (up to a whole bracketed paste), or keep a partial frame forever.
    let mut data = Vec::with_capacity(len.min(8192));
    let count = timeout(WRITE_LIMIT, input.take(len as u64).read_to_end(&mut data)).await??;
    if count != len {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(data)
}

async fn write(output: &mut (impl AsyncWrite + Unpin), packet: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(packet)?;
    if data.len() > MAX_PACKET {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    timeout(WRITE_LIMIT, async {
        output.write_u32(data.len() as u32).await?;
        output.write_all(&data).await
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use alter_zero::app::App;
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[tokio::test]
    async fn a_live_connection_discovers_paints_and_drains_keys_on_detach() {
        let root = tempfile::tempdir().unwrap();
        let mut owner = Host::start(root.path()).unwrap();
        let mut viewer = Host::start(root.path()).unwrap();
        let path = owner.directory.path(&owner.id).unwrap();
        let row = LiveSession::from_app(&App::new(), &owner.id, 42);
        let scan = viewer.discover(1);
        let Some(Notice::Probe(reply)) = owner.events.recv().await else {
            panic!("expected a probe");
        };
        reply.send(Some(row.clone())).unwrap();
        let Some(Notice::Rows(1, rows)) = viewer.events.recv().await else {
            panic!("expected the listing");
        };
        drop(scan);
        assert_eq!(rows, std::slice::from_ref(&row));

        let size = Size(60, 18);
        let keys = viewer.attach(&owner.id, 2, size, Some((5, 10))).unwrap();
        let Some(Notice::Attach {
            peer,
            size: requested,
            font,
            outbox,
        }) = owner.events.recv().await
        else {
            panic!("expected an attachment");
        };
        assert_eq!(requested, size);
        assert_eq!(font, Some((5, 10)));
        let buf = Buffer::with_lines(["a visible draft"]);
        let frame = SharedFrame::capture(&buf, Some((3, 0)), root.path());
        outbox.send_replace(Some(Arc::new(Screen {
            row,
            frame,
            inline_offset: None,
            opens: 0,
            decisions: 0,
        })));
        let Some(Notice::Frame(2, screen, done)) = viewer.events.recv().await else {
            panic!("expected the owner's screen");
        };
        assert_eq!(screen.frame.cursor(size.area()), Some((3, 0)));
        let mut displayed = Buffer::empty(size.area());
        screen.frame.paint(size.area(), &mut displayed);
        assert_eq!(displayed[(2, 0)].symbol(), "v");
        done.send(()).unwrap();

        // More input than the owner can accept before it drains notices.
        // A detach can race an outgoing repaint while the input task is
        // waiting for space. No accepted keys may disappear in that race.
        let events = [
            Event::Key(KeyCode::Left.into()),
            Event::Paste("one\n二".into()),
            Event::Resize(72, 20),
            Event::Key(KeyCode::Enter.into()),
        ];
        for event in events.iter().cycle().take(512) {
            keys.send(event.clone()).await.unwrap();
        }
        drop(keys);
        // Keep acknowledging frames until the owner ends the connection.
        let paint = tokio::spawn(async move {
            loop {
                match viewer.events.recv().await {
                    Some(Notice::Frame(2, _, done)) => {
                        let _ = done.send(());
                    }
                    Some(Notice::Ended(2)) => break,
                    _ => panic!("unexpected viewer notice"),
                }
            }
        });
        for _ in 0..24 {
            tokio::task::yield_now().await;
            outbox.send_modify(|_| {});
        }
        for (n, expected) in events.iter().cycle().take(512).enumerate() {
            outbox.send_modify(|_| {});
            let Some(Notice::Input(id, actual)) = owner.events.recv().await else {
                panic!("the keyboard closed after {n} events, before sending {expected:?}");
            };
            assert_eq!((id, &actual), (peer, expected));
        }
        assert!(matches!(owner.events.recv().await, Some(Notice::Left(id)) if id == peer));
        paint.await.unwrap();
        drop(owner);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn frames_preserve_key_modifiers_and_bracketed_paste_boundaries() {
        let mut wire = Vec::new();
        let events = [
            Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::ALT)),
            Event::Paste("一\ntwo\n".into()),
        ];
        for event in &events {
            write_key(&mut wire, event).await.unwrap();
        }
        let mut bytes = wire.as_slice();
        for event in events {
            assert_eq!(read_key(&mut bytes).await.unwrap(), Some(event));
        }
        assert!(bytes.is_empty());
    }

    #[tokio::test]
    async fn a_paste_is_bounded_by_its_actual_bytes_and_keeps_one_event() {
        let mut wire = Vec::new();
        let event = Event::Paste("\n".repeat(MAX_PACKET / 2 + 1));
        write_key(&mut wire, &event).await.unwrap();
        let mut input = wire.as_slice();
        assert!(read_key(&mut input).await.unwrap() == Some(event));
        assert!(input.is_empty());
    }

    #[tokio::test]
    async fn reject_a_long_frame_from_its_length_alone() {
        let header = u32::MAX.to_be_bytes();
        let err = read::<Event>(&mut header.as_slice(), MAX_PACKET)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn remote_geometry_is_bounded_before_rendering() {
        for size in [Size(0, 40), Size(160, 0), Size(4097, 1), Size(3000, 3000)] {
            assert!(size.checked().is_err());
        }
        assert_eq!(Size(80, 25).checked().unwrap().area().width, 80);
    }
}
