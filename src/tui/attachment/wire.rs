//! Framed live-chat protocol and cancellable socket jobs (`docs/agents/agent-center.md`).
//! Each producer waits for the previous event to reach its owning Session.
//! In the other direction one queued frame bounds a slow reader.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alter_zero::app::ChatStatus;
use alter_zero::stream::CancelToken;
use serde::{Deserialize, Serialize};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use super::super::resume::SessionRead;
use super::{Input, Size, Snapshot, Update, socket};

pub(super) type Sender = mpsc::UnboundedSender<SessionRead>;
pub(super) const VERSION: u8 = 4;
const HELLO: usize = 4096;
const INPUT: usize = 128 * 1024;
const OUTPUT: usize = 512 * 1024;
// One keyboard event (with space for JSON escaping) or one complete
// scrollback rebuild. The wire parts remain small and individually bounded.
pub(super) const MAX_PASTE: usize = 1024 * 1024;
const MAX_INPUT: usize = 6 * MAX_PASTE + INPUT;
const MAX_OUTPUT: usize = 16 * 1024 * 1024;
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
    Join(String, Option<Size>, mpsc::Sender<Update>),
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

/// The listener is tied to one locked file. Established connections are
/// tied to the interactive session, which can outlive that file on /clear.
struct Offer {
    listener: socket::Listener,
    id: String,
}

pub(super) struct Server {
    // Release the name synchronously while the recorder still owns the
    // lock. The task may be between polls when another writer resumes it.
    binding: Option<socket::Binding>,
    pub(super) job: Job,
    offers: mpsc::UnboundedSender<Option<Offer>>,
}

impl Server {
    /// Only recorder transitions enqueue here, never keys or frames.
    pub(super) fn withdraw(&mut self) {
        self.binding = None;
        let _ = self.offers.send(None);
    }

    pub(super) fn advertise(&mut self, path: &Path, id: &str) {
        if let Ok((binding, listener)) = socket::listen(path) {
            self.binding = Some(binding);
            let _ = self.offers.send(Some(Offer {
                listener,
                id: id.to_owned(),
            }));
        }
    }
}

async fn accept(offer: Option<&Offer>) -> io::Result<(UnixStream, String)> {
    let Some(offer) = offer else {
        return std::future::pending().await;
    };
    Ok((offer.listener.accept().await?, offer.id.clone()))
}

pub(super) fn serve(path: &Path, id: &str, tx: Sender) -> Server {
    let (offers, mut changes) = mpsc::unbounded_channel::<Option<Offer>>();
    let job = Job::start(move |token| async move {
        let mut offer: Option<Offer> = None;
        let mut clients = JoinSet::new();
        let mut serial = 0_u64;
        loop {
            tokio::select! {
                change = changes.recv() => {
                    let Some(next) = change else { break };
                    offer = next;
                }
                _ = clients.join_next(), if !clients.is_empty() => {}
                result = accept(offer.as_ref()) => {
                    let (stream, id) = match result {
                        Ok(pair) => pair,
                        Err(e) if matches!(e.kind(),
                            io::ErrorKind::PermissionDenied | io::ErrorKind::ConnectionAborted
                        ) => continue,
                        Err(_) => {
                            offer = None;
                            continue;
                        }
                    };
                    if clients.len() >= CONNECTIONS {
                        continue;
                    }
                    serial = serial.wrapping_add(1);
                    clients.spawn(host_client(
                        stream, id, token.clone(), serial, tx.clone(),
                    ));
                }
            }
        }
    });
    let mut server = Server {
        binding: None,
        job,
        offers,
    };
    server.advertise(path, id);
    server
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
    let (output, mut frames) = mpsc::channel(1);
    let event = |change| Event::Host(token.clone(), serial, change);
    deliver(&tx, event(Change::Join(hello.id, hello.size, output))).await?;
    let (mut rx, mut sink) = stream.split();
    // Never cancel a partial read to write a frame or vice versa. Only
    // cancel on disconnect, when the entire byte stream is discarded.
    let read = async {
        loop {
            let input: Input = socket::read_message(&mut rx, INPUT, MAX_INPUT).await?;
            if hello.size.is_none() {
                return Ok::<_, io::Error>(());
            }
            deliver(&tx, event(Change::Input(input))).await?;
        }
    };
    let write = async {
        while let Some(frame) = frames.recv().await {
            timeout(
                DEADLINE,
                socket::write_message(&mut sink, &frame, OUTPUT, MAX_OUTPUT),
            )
            .await??;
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
                while let Ok(Update::Screen(frame)) =
                    socket::read_message(&mut source, OUTPUT, MAX_OUTPUT).await
                {
                    if deliver(&tx, Event::Frame(token.clone(), Some(*frame)))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            };
            let write = async {
                while let Some(request) = input.recv().await {
                    timeout(
                        DEADLINE,
                        socket::write_message(&mut sink, &request, INPUT, MAX_INPUT),
                    )
                    .await??;
                }
                Ok::<_, io::Error>(())
            };
            tokio::select! { _ = read => {}, _ = write => {} }
        }
        let _ = deliver(&tx, Event::Frame(token, None)).await;
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Stamp, screen::Screen};
    use super::*;
    use alter_zero::app::App;
    use alter_zero::secrets::SecretRegistry;

    #[tokio::test]
    async fn a_clear_releases_the_old_name_immediately_without_dropping_open_screens() {
        let old = tempfile::NamedTempFile::new().unwrap();
        let new = tempfile::NamedTempFile::new().unwrap();
        let (tx, mut inbox) = mpsc::unbounded_channel();
        let mut host = serve(old.path(), "old", tx);
        let size = Size {
            width: 80,
            height: 24,
            font: None,
        };
        let mut viewer = join(old.path(), "old".into(), Some(size)).await.unwrap();
        let Some(SessionRead::Attachment(first)) = inbox.recv().await else {
            panic!("no first screen")
        };
        let Event::Host(_, first_id, Change::Join(rollout, _, _output)) = first.take() else {
            panic!("not a join")
        };
        assert_eq!(rollout, "old");
        host.withdraw();
        assert!(!socket::offered(old.path()));
        let _resumed = socket::listen(old.path()).expect("another writer may resume the old chat");
        host.advertise(new.path(), "new");
        let _second = join(new.path(), "new".into(), Some(size)).await.unwrap();
        let Some(SessionRead::Attachment(second)) = inbox.recv().await else {
            panic!("no second screen")
        };
        let Event::Host(_, second_id, Change::Join(rollout, _, _other_output)) = second.take()
        else {
            panic!("not a second join")
        };
        assert_eq!(rollout, "new");
        assert_ne!(first_id, second_id);
        socket::write(&mut viewer, &Input::Resize(size), INPUT)
            .await
            .unwrap();
        let Some(SessionRead::Attachment(input)) = inbox.recv().await else {
            panic!("lost the first screen")
        };
        assert!(
            matches!(input.take(), Event::Host(_, id, Change::Input(Input::Resize(_))) if id == first_id)
        );
    }

    #[tokio::test]
    async fn a_long_scrollback_joins_without_losing_history_or_falling_back() {
        let rollout = tempfile::NamedTempFile::new().unwrap();
        let (tx, mut inbox) = mpsc::unbounded_channel();
        let size = Size {
            width: 100,
            height: 35,
            font: None,
        };
        let _host = serve(rollout.path(), "test-id", tx.clone());
        let (_keys, rx) = mpsc::channel(2);
        let _viewer = attach(rollout.path().to_owned(), "test-id".into(), size, rx, tx);
        let mut app = App::new();
        for i in 0..3600 {
            app.record_user_message(&format!("{i}: {}", "long conversation ".repeat(4)));
        }
        let mut renderer = Screen::new(size, Path::new("/"));
        let paint = renderer.paint(&mut app, &SecretRegistry::default()).0;
        let count = paint.rows.len();
        assert!(count >= 7200);
        let update = Update::Screen(Box::new(Snapshot {
            stamp: Stamp::current(&app, 0),
            receipt: 0,
            accepted: false,
            paint,
        }));
        assert!(serde_json::to_vec(&update).unwrap().len() > OUTPUT);
        let Some(SessionRead::Attachment(join)) = inbox.recv().await else {
            panic!("no join")
        };
        let Event::Host(_, _, Change::Join(_, _, output)) = join.take() else {
            panic!("not a live connection")
        };
        output.send(update).await.unwrap();
        let Some(SessionRead::Attachment(delivery)) = inbox.recv().await else {
            panic!("no paint")
        };
        let Event::Frame(_, Some(frame)) = delivery.take() else {
            panic!("large history closed the live connection")
        };
        assert_eq!(frame.paint.rows.len(), count);
        assert!(
            frame
                .paint
                .rows
                .into_iter()
                .rev()
                .nth(1)
                .unwrap()
                .line(&[])
                .to_string()
                .contains("3599:")
        );
    }
}
