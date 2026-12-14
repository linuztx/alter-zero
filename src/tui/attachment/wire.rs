//! Framed live-chat protocol and cancellable socket jobs (`docs/agents/agent-center.md`).
//! Each producer waits for the previous event to reach its owning Session.
//! In the other direction a slow reader sees only the most recent frame.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alter_zero::app::ChatStatus;
use alter_zero::stream::CancelToken;
use serde::{Deserialize, Serialize};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use super::super::resume::SessionRead;
use super::{Input, Peer, Size, Snapshot, Update, socket};

pub(super) type Sender = mpsc::UnboundedSender<SessionRead>;
const VERSION: u8 = 1;
const HELLO: usize = 4096;
const INPUT: usize = 128 * 1024;
const OUTPUT: usize = 512 * 1024;
const DEADLINE: Duration = Duration::from_secs(5);
const CONNECTIONS: usize = 32;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Hello {
    version: u8,
    id: String,
    /// None is an inventory subscription with no input rights.
    size: Option<Size>,
}

pub(super) enum Change {
    Join(Peer),
    Leave,
    Input(Input),
}

pub(super) enum Event {
    Host(CancelToken, u64, Change),
    Status(CancelToken, PathBuf, ChatStatus),
    Frame(CancelToken, Option<Snapshot>),
}

/// Reuse the existing fair session-read branch without allowing a socket
/// to fill its unbounded channel. One outstanding delivery per connection.
pub(in crate::tui) struct Delivery(Event, oneshot::Sender<()>);

impl Delivery {
    pub(super) fn take(self) -> Event {
        let _ = self.1.send(());
        self.0
    }
}

async fn deliver(tx: &Sender, event: Event) -> io::Result<()> {
    let (sent, receipt) = oneshot::channel();
    tx.send(SessionRead::Attachment(Box::new(Delivery(event, sent))))
        .map_err(|_| io::ErrorKind::BrokenPipe)?;
    receipt.await.map_err(|_| io::ErrorKind::BrokenPipe.into())
}

/// The token also fences deliveries already queued when the job is aborted.
pub(super) struct Job {
    pub(super) token: CancelToken,
    task: JoinHandle<()>,
}

impl Job {
    fn start<F: Future<Output = ()> + Send + 'static>(run: impl FnOnce(CancelToken) -> F) -> Self {
        let token = CancelToken::new();
        let task = tokio::spawn(run(token.clone()));
        Self { token, task }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Only called on adoption of an already locked rollout. A failed bind is
/// non-fatal: the independent file follower still works.
pub(super) fn serve(path: &Path, id: &str, tx: Sender) -> Job {
    let listener = socket::listen(path);
    let id = id.to_owned();
    Job::start(move |token| async move {
        let Ok(listener) = listener else { return };
        let mut clients = JoinSet::new();
        let mut serial = 0_u64;
        loop {
            tokio::select! {
                _ = clients.join_next(), if !clients.is_empty() => {}
                result = listener.accept() => {
                    let stream = match result {
                        Ok(stream) => stream,
                        Err(e) if matches!(e.kind(),
                            io::ErrorKind::PermissionDenied | io::ErrorKind::ConnectionAborted
                        ) => continue,
                        Err(_) => break,
                    };
                    if clients.len() >= CONNECTIONS {
                        continue;
                    }
                    serial = serial.wrapping_add(1);
                    clients.spawn(host_client(
                        stream, id.clone(), token.clone(), serial, tx.clone(),
                    ));
                }
            }
        }
        // A failed listener mustn't abort a granted client behind the
        // host's back. Existing connections still deliver their Leave.
        drop(listener);
        while clients.join_next().await.is_some() {}
    })
}

async fn host_client(
    mut stream: UnixStream,
    id: String,
    token: CancelToken,
    serial: u64,
    tx: Sender,
) -> io::Result<()> {
    let hello: Hello = timeout(DEADLINE, socket::read(&mut stream, HELLO)).await??;
    if hello.version != VERSION || hello.id != id {
        return Ok(());
    }
    timeout(DEADLINE, socket::write(&mut stream, &hello, HELLO)).await??;
    let (output, mut frames) = watch::channel(None);
    let event = |change| Event::Host(token.clone(), serial, change);
    let peer = Peer {
        size: hello.size,
        output,
        receipt: 0,
        refused: false,
    };
    deliver(&tx, event(Change::Join(peer))).await?;
    let (mut rx, mut sink) = stream.split();
    // Never cancel a partial read to write a frame or vice versa. Only
    // cancel on disconnect, when the entire byte stream is discarded.
    let read = async {
        loop {
            let input: Input = socket::read(&mut rx, INPUT).await?;
            if hello.size.is_none() {
                return Ok::<_, io::Error>(());
            }
            deliver(&tx, event(Change::Input(input))).await?;
        }
    };
    let write = async {
        while frames.changed().await.is_ok() {
            let frame = frames.borrow_and_update().clone();
            if let Some(frame) = frame {
                timeout(DEADLINE, socket::write(&mut sink, &*frame, OUTPUT)).await??;
            }
        }
        Ok::<_, io::Error>(())
    };
    tokio::select! { _ = read => {}, _ = write => {} }
    drop(frames);
    deliver(&tx, event(Change::Leave)).await
}

async fn join(path: &Path, id: String, size: Option<Size>) -> io::Result<UnixStream> {
    timeout(DEADLINE, async {
        let mut stream = socket::connect(path).await?;
        let hello = Hello {
            version: VERSION,
            id,
            size,
        };
        socket::write(&mut stream, &hello, HELLO).await?;
        if socket::read::<Hello>(&mut stream, HELLO).await? != hello {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(stream)
    })
    .await?
}

pub(super) fn subscribe(offers: Vec<(PathBuf, String)>, tx: Sender) -> Job {
    Job::start(move |token| async move {
        let mut subscriptions = JoinSet::new();
        for (path, id) in offers {
            let token = token.clone();
            let tx = tx.clone();
            subscriptions.spawn(async move {
                let Ok(mut stream) = join(&path, id, None).await else {
                    return;
                };
                while let Ok(Update::Status(status)) = socket::read(&mut stream, HELLO).await {
                    if deliver(&tx, Event::Status(token.clone(), path.clone(), status))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = deliver(&tx, Event::Status(token, path, ChatStatus::Inactive)).await;
            });
        }
        while subscriptions.join_next().await.is_some() {}
    })
}

pub(super) fn attach(
    path: PathBuf,
    id: String,
    size: Size,
    mut input: mpsc::Receiver<Input>,
    tx: Sender,
) -> Job {
    Job::start(move |token| async move {
        if let Ok(mut stream) = join(&path, id, Some(size)).await {
            let (mut source, mut sink) = stream.split();
            let read = async {
                while let Ok(Update::Mirror(mut frame)) = socket::read(&mut source, OUTPUT).await {
                    // Treat every remote string as text, even on a same-UID socket.
                    for line in &mut frame.lines {
                        line.retain(|c| !c.is_control());
                    }
                    if deliver(&tx, Event::Frame(token.clone(), Some(frame)))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            };
            let write = async {
                while let Some(request) = input.recv().await {
                    timeout(DEADLINE, socket::write(&mut sink, &request, INPUT)).await??;
                }
                Ok::<_, io::Error>(())
            };
            tokio::select! { _ = read => {}, _ = write => {} }
        }
        let _ = deliver(&tx, Event::Frame(token, None)).await;
    })
}
