//! What the two HTTP transports share: the thread their traffic runs on, and
//! how a response is read (`docs/extensions/mcp.md` *Requests beside each
//! other*).
//!
//! Every remote server's requests are tasks on that one thread. Giving a
//! request up ends its task there and then, which closes its connection —
//! how streamable HTTP cancels — and a stream the server talks on stays open
//! all day without a thread of its own.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::mcp::{SseEvent, SseParser};

use super::{MAX_MESSAGE_BYTES, Room, TransportError, cap_size, lossy_text, too_large};

/// How long a message nobody waits for — an answer to the server, a
/// cancellation — may take to be delivered.
const SEND_OFF_TIME: Duration = Duration::from_secs(30);

/// How much of an error body is kept for the message that reports it.
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

/// Work under way on the network thread, which ends when this is dropped.
pub(super) struct Work(JoinHandle<()>);

impl Drop for Work {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Start `work` on the network thread.
pub(super) fn start(
    work: impl Future<Output = ()> + Send + 'static,
) -> Result<Work, TransportError> {
    Ok(Work(network()?.spawn(work)))
}

/// Start delivering a message nobody waits for, and leave it to its end. An
/// answer waits its turn, and keeps its `room` until it is delivered.
pub(super) fn send_off(room: Option<Room>, deliver: impl Future<Output = ()> + Send + 'static) {
    if let Ok(network) = network() {
        network.spawn(async move {
            let deliver = async {
                let _turn = match &room {
                    Some(room) => room.turn().await,
                    None => None,
                };
                deliver.await;
            };
            let _ = tokio::time::timeout(SEND_OFF_TIME, deliver).await;
        });
    }
}

/// The network thread, started by the first server that needs one.
fn network() -> Result<Handle, TransportError> {
    static NETWORK: Mutex<Option<Handle>> = Mutex::new(None);
    let mut network = NETWORK.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(handle) = network.as_ref() {
        return Ok(handle.clone());
    }
    let failed = |e: std::io::Error| TransportError::Failed(format!("no network thread: {e}"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed)?;
    let handle = runtime.handle().clone();
    std::thread::Builder::new()
        .name("mcp-network".to_string())
        .spawn(move || runtime.block_on(std::future::pending::<()>()))
        .map_err(failed)?;
    Ok(network.insert(handle).clone())
}

/// The headers a remote transport sends: the config's own, plus the OAuth
/// bearer when one is stored.
#[derive(Debug, Clone, Default)]
pub struct RemoteHeaders {
    pub headers: BTreeMap<String, String>,
    pub bearer: Option<String>,
}

impl RemoteHeaders {
    pub(super) fn apply(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        for (key, value) in &self.headers {
            req = req.header(key, value);
        }
        // A configured Authorization header wins over a stored token — the
        // user wrote it down on purpose.
        let has_auth = self
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("authorization"));
        if !has_auth && let Some(bearer) = &self.bearer {
            req = req.header("Authorization", format!("Bearer {bearer}"));
        }
        req
    }
}

/// A POST of one JSON-RPC message, whose answer may come as JSON or as an
/// event stream.
pub(super) fn post(
    url: &str,
    remote: &RemoteHeaders,
    message: String,
) -> Result<reqwest::RequestBuilder, TransportError> {
    let req = client()?
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .body(message);
    Ok(remote.apply(req))
}

/// A GET of the stream a server talks on.
pub(super) fn get_stream(
    url: &str,
    remote: &RemoteHeaders,
) -> Result<reqwest::RequestBuilder, TransportError> {
    Ok(remote.apply(client()?.get(url).header("Accept", "text/event-stream")))
}

fn client() -> Result<reqwest::Client, TransportError> {
    crate::llm::mcp_http_client().map_err(|e| TransportError::Failed(e.to_string()))
}

/// The sign-in a response asks for: a `401`, or a `403` that is an
/// authentication state rather than a refusal — the challenge's
/// `insufficient_scope` (RFC 6750 §3.1) says the token is fine but grants too
/// little, the step-up the OAuth flow answers.
pub(super) fn wants_auth(response: &reqwest::Response) -> Option<TransportError> {
    let challenge = header(response, "www-authenticate");
    let wanted = match response.status().as_u16() {
        401 => true,
        403 => challenge
            .as_ref()
            .is_some_and(|c| c.to_ascii_lowercase().contains("insufficient_scope")),
        _ => false,
    };
    wanted.then_some(TransportError::NeedsAuth(challenge))
}

/// A response header's text, when it is there and is text.
pub(super) fn header(response: &reqwest::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// Is the response an event stream?
pub(super) fn is_event_stream(response: &reqwest::Response) -> bool {
    header(response, "content-type")
        .is_some_and(|kind| kind.to_ascii_lowercase().contains("text/event-stream"))
}

/// A request that got no answer, in words: the HTTP client's own — which
/// name only the URL, "error sending request for url (…)" — and every cause
/// under them, which is where the reason is: refused, no such host, a
/// certificate nobody trusts, a proxy's tunnel that failed.
pub(super) fn request_failed(error: &reqwest::Error) -> String {
    format!("request failed: {}", crate::llm::transport_message(error))
}

/// A message's whole body.
pub(super) async fn read_body(response: reqwest::Response) -> Result<String, String> {
    read_body_capped(response, MAX_MESSAGE_BYTES).await
}

/// What an error's body says, as much of it as the message about it needs.
pub(super) async fn read_error_body(response: reqwest::Response) -> String {
    read_body_capped(response, MAX_ERROR_BODY_BYTES)
        .await
        .unwrap_or_default()
}

/// Read a whole body of at most `cap` bytes, decoded lossily.
async fn read_body_capped(mut response: reqwest::Response, cap: usize) -> Result<String, String> {
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) => return Ok(lossy_text(body)),
            Err(e) => {
                return Err(format!(
                    "read failed: {}",
                    crate::llm::transport_message(&e)
                ));
            }
        }
        if body.len() > cap {
            return Err(format!("the server's answer is over {}", cap_size(cap)));
        }
    }
}

/// Why a stream has no next event to give.
pub(super) enum NoEvent {
    /// It ended, or broke.
    Ended,
    /// The event, or a line of it, is over the cap, said in words.
    TooLarge(String),
}

/// An event stream as it comes.
pub(super) struct Events {
    response: reqwest::Response,
    read: LineBuffer,
    parser: SseParser,
}

impl Events {
    pub(super) fn of(response: reqwest::Response) -> Self {
        Self {
            response,
            read: LineBuffer::default(),
            parser: SseParser::new(MAX_MESSAGE_BYTES),
        }
    }

    /// Where the stream got to, and how long to wait before its rest is asked
    /// for, as far as it said ([`SseParser::last_id`], [`SseParser::retry`]).
    pub(super) fn place(&self) -> (Option<&str>, Option<Duration>) {
        (self.parser.last_id(), self.parser.retry())
    }

    /// The next event. Its lines are decoded lossily: invalid UTF-8 from a
    /// misbehaving server costs a replacement character, not the stream.
    pub(super) async fn next(&mut self) -> Result<SseEvent, NoEvent> {
        let too_large = || NoEvent::TooLarge(too_large(MAX_MESSAGE_BYTES));
        loop {
            while let Some(line) = self.read.line() {
                match self.parser.push_line(&lossy_text(line)) {
                    Ok(Some(event)) => return Ok(event),
                    Ok(None) => {}
                    Err(_) => return Err(too_large()),
                }
            }
            if self.read.held() > MAX_MESSAGE_BYTES {
                return Err(too_large());
            }
            match self.response.chunk().await {
                Ok(Some(chunk)) => self.read.push(&chunk),
                Ok(None) | Err(_) => return Err(NoEvent::Ended),
            }
        }
    }
}

/// The bytes of a stream that are not read as lines yet.
#[derive(Default)]
struct LineBuffer {
    bytes: Vec<u8>,
    /// Where the next line starts.
    start: usize,
    /// How far a line's end was looked for.
    searched: usize,
}

impl LineBuffer {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes.drain(..self.start);
        self.searched -= self.start;
        self.start = 0;
        self.bytes.extend_from_slice(chunk);
    }

    /// How much of a line is held without its end.
    fn held(&self) -> usize {
        self.bytes.len() - self.start
    }

    fn line(&mut self) -> Option<Vec<u8>> {
        let Some(end) = self.bytes[self.searched..].iter().position(|b| *b == b'\n') else {
            self.searched = self.bytes.len();
            return None;
        };
        let end = self.searched + end;
        // Whichever is shorter is copied, the line or what follows it: one
        // line can be megabytes, and one chunk can hold hundreds.
        let line = if end - self.start < self.bytes.len() - end {
            let line = self.bytes[self.start..end].to_vec();
            self.start = end + 1;
            line
        } else {
            let rest = self.bytes.split_off(end + 1);
            let mut line = std::mem::replace(&mut self.bytes, rest);
            line.truncate(end);
            line.drain(..self.start);
            self.start = 0;
            line
        };
        self.searched = self.start;
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::sync::Semaphore;

    use super::*;

    /// The lines are the text between the `\n`s wherever the chunks end, and
    /// what has no end yet is held, not given.
    #[test]
    fn a_stream_reads_as_the_same_lines_however_it_is_cut() {
        let long = "x".repeat(300);
        let text = format!("data: one\r\n\n{long}\n: keep-alive\n\ndata: é\nunfinished");
        let expected: Vec<&str> = text.split('\n').collect();
        let (unfinished, whole) = expected.split_last().expect("lines");
        for size in [1, 2, 3, 7, 64, 299, 4096] {
            let mut buffer = LineBuffer::default();
            let mut lines = Vec::new();
            for chunk in text.as_bytes().chunks(size) {
                buffer.push(chunk);
                while let Some(line) = buffer.line() {
                    lines.push(lossy_text(line));
                }
            }
            assert_eq!(lines, whole, "in chunks of {size}");
            assert_eq!(buffer.held(), unfinished.len());
        }
    }

    /// Bytes that are no text cost a replacement character each, and valid
    /// ones are kept as they came.
    #[test]
    fn a_line_that_is_not_utf8_is_still_a_line() {
        let mut buffer = LineBuffer::default();
        buffer.push(b"{\"a\":\"\xc3\xa9\"}\r\n\xff\xfe not utf-8\n");
        let mut line = || buffer.line().map(lossy_text);
        assert_eq!(line().as_deref(), Some("{\"a\":\"é\"}\r"));
        assert_eq!(line().as_deref(), Some("\u{fffd}\u{fffd} not utf-8"));
        assert_eq!(line(), None);
    }

    /// What is dropped is stopped, and what is sent off is not.
    #[test]
    fn dropped_work_ends_at_once() {
        struct Tells(std::sync::mpsc::Sender<&'static str>);
        impl Drop for Tells {
            fn drop(&mut self) {
                let _ = self.0.send("ended");
            }
        }
        let (tell, told) = std::sync::mpsc::channel();
        let (started, running) = std::sync::mpsc::channel();
        let ends = Tells(tell);
        let work = start(async move {
            let _ends = ends;
            let _ = started.send(());
            std::future::pending::<()>().await;
        })
        .expect("a network thread");
        let wait = std::time::Duration::from_secs(10);
        running.recv_timeout(wait).expect("it runs");
        assert!(told.try_recv().is_err(), "it is under way");
        drop(work);
        assert_eq!(told.recv_timeout(wait), Ok("ended"));
        let (done, finished) = std::sync::mpsc::channel();
        send_off(None, async move {
            let _ = done.send(());
        });
        finished.recv_timeout(wait).expect("it runs to its end");
    }

    /// An answer takes up its room, and its turn, until it is delivered.
    #[test]
    fn an_answer_keeps_its_room_until_it_is_delivered() {
        let [rooms, turns] = [(); 2].map(|()| Arc::new(Semaphore::new(1)));
        let room = Room {
            _kept: Arc::clone(&rooms).try_acquire_owned().expect("room"),
            turns: Arc::clone(&turns),
        };
        let (tell, told) = std::sync::mpsc::channel();
        let (deliver, delivered) = tokio::sync::oneshot::channel::<()>();
        send_off(Some(room), async move {
            let _ = tell.send(());
            let _ = delivered.await;
        });
        let wait = Duration::from_secs(10);
        told.recv_timeout(wait).expect("it is under way");
        let free = || [&rooms, &turns].map(|kept| kept.available_permits());
        assert_eq!(free(), [0, 0]);
        drop(deliver);
        let started = std::time::Instant::now();
        while free() != [1, 1] {
            assert!(started.elapsed() < wait, "kept for good");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
