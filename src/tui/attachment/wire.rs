//! Framed live-chat protocol and cancellable socket jobs (`docs/agents/agent-center.md`).
//! Each producer waits for the previous event to reach its owning Session.
//! In the other direction one queued frame bounds a slow reader.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alter_zero::app::ChatStatus;
use alter_zero::stream::CancelToken;
use serde::{Deserialize, Serialize};
use tokio::net::UnixStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep_until, timeout};

use super::super::resume::SessionRead;
use super::{Input, Size, Snapshot, Update, socket};

pub(super) type Sender = mpsc::UnboundedSender<SessionRead>;
pub(super) const VERSION: u8 = 6;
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

/// Retry only the failed operation. Keep its deadline across unrelated
/// frame ticks and client completions; healthy listeners never poll.
struct Retry {
    at: Instant,
    delay: Duration,
}

impl Retry {
    fn failed(previous: Option<Self>, now: Instant) -> Self {
        let delay = previous.map_or(Duration::from_millis(100), |last| {
            (last.delay * 2).min(Duration::from_secs(2))
        });
        Self {
            at: now + delay,
            delay,
        }
    }
}

/// The listener is tied to one locked file. Established connections are
/// tied to the interactive session, which can outlive that file on /clear.
struct Offer {
    listener: socket::Listener,
    id: String,
    retry: Option<Retry>,
}

pub(super) struct Server {
    // Release the name synchronously while the recorder still owns the
    // lock. The task may be between polls when another writer resumes it.
    binding: Option<socket::Binding>,
    retry: Option<Retry>,
    pub(super) job: Job,
    offers: mpsc::UnboundedSender<Option<Offer>>,
}

impl Server {
    pub(super) fn withdraw(&mut self) {
        self.binding = None;
        self.retry = None;
        let _ = self.offers.send(None);
    }

    /// The recorder still holds this file. Request a wake only if binding
    /// failed; no detached timer can rebind a file the recorder has let go.
    pub(super) fn advertise(&mut self, path: &Path, id: &str) -> Option<Duration> {
        if self.binding.is_some() {
            return None;
        }
        self.publish(path, id, Instant::now())
    }

    fn publish(&mut self, path: &Path, id: &str, now: Instant) -> Option<Duration> {
        if let Some(retry) = &self.retry
            && retry.at > now
        {
            return Some(retry.at - now);
        }
        match socket::listen(path) {
            Ok((binding, listener)) => {
                self.binding = Some(binding);
                self.retry = None;
                let _ = self.offers.send(Some(Offer {
                    listener,
                    id: id.to_owned(),
                    retry: None,
                }));
                None
            }
            Err(_) => {
                let retry = Retry::failed(self.retry.take(), now);
                let delay = retry.delay;
                self.retry = Some(retry);
                Some(delay)
            }
        }
    }
}

async fn accept(offer: Option<&mut Offer>) -> (UnixStream, String) {
    let Some(offer) = offer else {
        return std::future::pending().await;
    };
    loop {
        if let Some(retry) = &offer.retry {
            sleep_until(retry.at).await;
        }
        match offer.listener.accept().await {
            Ok(stream) => {
                offer.retry = None;
                return (stream, offer.id.clone());
            }
            // A rejected peer or an early disconnect affects that client
            // only. In particular macOS can report NotConnected while
            // fetching credentials for a peer which has already gone.
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::PermissionDenied
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::NotConnected
                ) =>
            {
                offer.retry = None
            }
            // Descriptor pressure can leave the same connection queued:
            // don't spin, and don't discard the bound listener either.
            Err(_) => offer.retry = Some(Retry::failed(offer.retry.take(), Instant::now())),
        }
    }
}

// A full collection of open task lists must not displace a keyboard.
// Until we have a checked hello we don't know which budget to charge.
struct Slots {
    screens: Semaphore,
    lists: Semaphore,
}

pub(super) fn serve(tx: Sender) -> Server {
    let (offers, mut changes) = mpsc::unbounded_channel::<Option<Offer>>();
    let job = Job::start(move |token| async move {
        let mut offer: Option<Offer> = None;
        let mut clients = JoinSet::new();
        let handshakes = Arc::new(Semaphore::new(CONNECTIONS));
        let slots = Arc::new(Slots {
            screens: Semaphore::new(CONNECTIONS),
            lists: Semaphore::new(CONNECTIONS),
        });
        let mut serial = 0_u64;
        loop {
            tokio::select! {
                // Withdraw before accepting again. Reap finished tasks
                // before reusing their slots, even under a flood of hellos.
                biased;
                change = changes.recv() => {
                    let Some(next) = change else { break };
                    offer = next;
                }
                _ = clients.join_next(), if !clients.is_empty() => {}
                (stream, id) = accept(offer.as_mut()) => {
                    let Ok(pending) = handshakes.clone().try_acquire_owned() else {
                        continue;
                    };
                    serial = serial.wrapping_add(1);
                    clients.spawn(host_client(
                        stream, id, token.clone(), serial, tx.clone(), pending, slots.clone(),
                    ));
                }
            }
        }
    });
    Server {
        binding: None,
        retry: None,
        job,
        offers,
    }
}

async fn host_client(
    mut stream: UnixStream,
    id: String,
    token: CancelToken,
    serial: u64,
    tx: Sender,
    pending: OwnedSemaphorePermit,
    slots: Arc<Slots>,
) -> io::Result<()> {
    let hello: Hello = timeout(DEADLINE, socket::read(&mut stream, HELLO)).await??;
    if hello.version != VERSION || hello.id != id {
        return Ok(());
    }
    let budget = if hello.size.is_some() {
        &slots.screens
    } else {
        &slots.lists
    };
    let Ok(_slot) = budget.try_acquire() else {
        return Ok(());
    };
    drop(pending);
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
    mut input: mpsc::Receiver<Arc<Input>>,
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
                        socket::write_message(&mut sink, request.as_ref(), INPUT, MAX_INPUT),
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
    async fn a_failed_bind_waits_for_backoff_then_republishes_on_the_same_server() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let previous = socket::listen(file.path()).unwrap();
        let (tx, _inbox) = mpsc::unbounded_channel();
        let mut host = serve(tx);
        let start = Instant::now();
        let delay = host.publish(file.path(), "chat", start).unwrap();
        let retry = start + delay;
        let longer = host.publish(file.path(), "chat", retry).unwrap();
        assert!(longer > delay);
        drop(previous);
        assert_eq!(host.publish(file.path(), "chat", retry), Some(longer));
        assert!(host.binding.is_none(), "an unrelated key retried too early");
        assert_eq!(host.publish(file.path(), "chat", retry + longer), None);
        assert!(host.binding.is_some());
        let _viewer = join(file.path(), "chat".into(), None).await.unwrap();
        host.withdraw();
        assert!(!socket::offered(file.path()));
    }

    #[tokio::test]
    async fn a_full_set_of_task_lists_does_not_displace_an_interactive_viewer() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (tx, mut inbox) = mpsc::unbounded_channel();
        let mut host = serve(tx);
        assert_eq!(host.advertise(file.path(), "chat"), None);
        let mut inventories = Vec::new();
        for _ in 0..CONNECTIONS {
            let client = join(file.path(), "chat".into(), None).await.unwrap();
            let Some(SessionRead::Attachment(event)) = inbox.recv().await else {
                panic!("missing inventory")
            };
            let Event::Host(_, _, Change::Join(_, None, output)) = event.take() else {
                panic!("wrong connection type")
            };
            inventories.push((client, output));
        }
        let size = Size {
            width: 80,
            height: 24,
            font: None,
        };
        let _viewer = join(file.path(), "chat".into(), Some(size))
            .await
            .expect("subscriptions took the interactive slots");
        assert!(join(file.path(), "chat".into(), None).await.is_err());
    }

    #[tokio::test]
    async fn a_clear_releases_the_old_name_immediately_without_dropping_open_screens() {
        let old = tempfile::NamedTempFile::new().unwrap();
        let new = tempfile::NamedTempFile::new().unwrap();
        let (tx, mut inbox) = mpsc::unbounded_channel();
        let mut host = serve(tx);
        assert_eq!(host.advertise(old.path(), "old"), None);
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
        let previous = socket::listen(new.path()).unwrap();
        assert!(host.advertise(new.path(), "new").is_some());
        drop(previous);
        let when = host.retry.as_ref().unwrap().at;
        assert_eq!(host.publish(new.path(), "new", when), None);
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
        let mut host = serve(tx.clone());
        assert_eq!(host.advertise(rollout.path(), "test-id"), None);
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
            applied: 0,
            last_edit: 0,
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
