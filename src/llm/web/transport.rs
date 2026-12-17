//! One on-demand provider request for the native web tools (`docs/tools/web.md`).
//! The hosted MCP endpoints take a stateless call. They share the normal
//! client's trust roots, identity and SSE parser, without a server lifecycle.

use std::cell::Cell;
use std::future::poll_fn;
use std::task::Poll;
use std::time::{Duration, Instant};

use reqwest::{Client, Response, header};
use serde_json::value::RawValue;
use tokio::runtime::Runtime;

use super::{Failure, Request};
use crate::mcp::SseParser;
use crate::stream::CancelToken;

/// Count *all* bytes before parsing, including SSE comments and notifications.
/// Independent of the model's character budget.
const MAX_BYTES: usize = 4 * 1024 * 1024;

// A tool thread lives for a turn. Reuse its pool across calls and pages,
// driving it only during a request. There is no web thread or idle poll.
thread_local! {
    static POOL: Cell<Option<(Runtime, Client)>> = const { Cell::new(None) };
}

fn open_pool() -> Result<(Runtime, Client), Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::Temporary)?;
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .user_agent(crate::mcp::user_agent())
        // Only the configured endpoint may receive the key and query.
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never());
    for cert in crate::llm::extra_root_certificates() {
        builder = builder.add_root_certificate(cert);
    }
    // The unit tests use loopback sockets only. A machine without a
    // localhost NO_PROXY entry must never send their requests to a proxy.
    #[cfg(test)]
    let builder = builder.no_proxy();
    Ok((runtime, builder.build().map_err(|_| Failure::Rejected)?))
}

pub(super) fn send(
    request: Request,
    deadline: Instant,
    cancel: &CancelToken,
) -> Result<String, Failure> {
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    let (runtime, client) = POOL.take().map_or_else(open_pool, Ok)?;
    let result = runtime.block_on(async {
        let mut armed = None;
        let cancelled = poll_fn(|cx| {
            armed.get_or_insert_with(|| cancel.wake_on_cancel(cx.waker()));
            if cancel.is_cancelled() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        });
        tokio::select! {
            biased;
            _ = cancelled => Err(Failure::Cancelled),
            _ = tokio::time::sleep_until(deadline.into()) => Err(Failure::Timeout),
            answer = exchange(&client, request) => answer,
        }
    });
    if matches!(result, Err(Failure::Cancelled | Failure::Timeout)) {
        // Drop the driver as well as the future. Even a stalled connection
        // must close now, without waiting for the next tool call or DNS.
        runtime.shutdown_background();
    } else {
        POOL.set(Some((runtime, client)));
    }
    result
}

async fn exchange(client: &Client, request: Request) -> Result<String, Failure> {
    let mcp = request.body.is_some();
    let mut builder = match request.body {
        Some(json) => client.post(request.url).json(&json),
        None => client.get(request.url),
    };
    for (name, value) in request.headers {
        let mut value = header::HeaderValue::from_str(&value).map_err(|_| Failure::Rejected)?;
        value.set_sensitive(true);
        builder = builder.header(name, value);
    }
    // Never return a URL, error document or authentication challenge.
    let response = builder.send().await.map_err(network_failure)?;
    match response.status().as_u16() {
        200..=299 => read(response, mcp).await,
        401 | 511 => Err(Failure::Auth),
        429 => Err(Failure::RateLimited(
            response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.trim().parse().ok()),
        )),
        408 | 500..=599 => Err(Failure::Temporary),
        _ => Err(Failure::Rejected),
    }
}

/// A blocked connection or rustls rejecting a peer is a hard stop. Inspect
/// typed causes without formatting any of them (even a URL may be private).
fn network_failure(error: reqwest::Error) -> Failure {
    use std::error::Error;
    use std::io::ErrorKind;

    if error.is_builder() || error.is_redirect() {
        return Failure::Rejected;
    }
    let mut cause = error.source();
    while let Some(source) = cause {
        cause = if let Some(io) = source.downcast_ref::<std::io::Error>() {
            if matches!(
                io.kind(),
                ErrorKind::InvalidData | ErrorKind::PermissionDenied
            ) {
                return Failure::Rejected;
            }
            // The HTTPS connector wraps the TLS I/O error in an "other"
            // I/O error. Its source() would skip the inner I/O kind.
            io.get_ref().map(|inner| inner as &dyn Error)
        } else {
            source.source()
        };
    }
    Failure::Temporary
}

async fn read(mut response: Response, mcp: bool) -> Result<String, Failure> {
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(Failure::TooLarge);
    }
    let stream = mcp
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"));
    let mut parser = SseParser::new(MAX_BYTES);
    let mut buffer = Vec::new();
    let mut total = 0;
    while let Some(chunk) = response.chunk().await.map_err(network_failure)? {
        total += chunk.len();
        if total > MAX_BYTES {
            return Err(Failure::TooLarge);
        }
        if !stream {
            buffer.extend_from_slice(&chunk);
        } else if let Some(reply) = events(&mut parser, &mut buffer, &chunk)? {
            return Ok(reply);
        }
    }
    if stream {
        // Some endpoints close without the final blank line.
        return events(&mut parser, &mut buffer, b"\n\n")?.ok_or(Failure::InvalidResponse);
    }
    let text = String::from_utf8(buffer).map_err(|_| Failure::InvalidResponse)?;
    if text.trim().is_empty() || (mcp && !is_reply(&text)) {
        return Err(Failure::InvalidResponse);
    }
    Ok(text)
}

/// A TCP chunk may split a UTF-8 character. Decode only complete lines.
fn events(
    parser: &mut SseParser,
    line: &mut Vec<u8>,
    chunk: &[u8],
) -> Result<Option<String>, Failure> {
    for part in chunk.split_inclusive(|&b| b == b'\n') {
        let Some(part) = part.strip_suffix(b"\n") else {
            line.extend_from_slice(part);
            break;
        };
        line.extend_from_slice(part);
        let text = std::str::from_utf8(line).map_err(|_| Failure::InvalidResponse)?;
        if let Some(event) = parser.push_line(text).map_err(|_| Failure::TooLarge)?
            && is_reply(&event.data)
        {
            return Ok(Some(event.data));
        }
        line.clear();
    }
    Ok(None)
}

/// The one call has id 1. Like the MCP client, accept an echoed string
/// or integral float and an error with a null id. Leave the body borrowed
/// until the provider decodes the fields it needs.
fn is_reply(text: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Envelope<'a> {
        #[serde(borrow)]
        id: Option<&'a RawValue>,
        method: Option<serde::de::IgnoredAny>,
        #[serde(borrow)]
        result: Option<&'a RawValue>,
        #[serde(borrow)]
        error: Option<&'a RawValue>,
    }
    let Ok(reply) = serde_json::from_str::<Envelope>(text) else {
        return false;
    };
    let id_matches = match reply.id {
        Some(id) => matches!(id.get(), "1" | "\"1\"" | "1.0"),
        None => reply.error.is_some(),
    };
    reply.method.is_none()
        && id_matches
        && match (reply.result, reply.error) {
            (Some(body), None) | (None, Some(body)) => body.get().starts_with('{'),
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;

    fn request(url: String) -> Request {
        Request {
            url,
            headers: vec![("x-api-key", "only-for-this-recipient".into())],
            body: Some(serde_json::json!({"id":1})),
        }
    }

    // The loopback stand-in reads the whole request before it answers, so
    // even a refusal cannot race with a POST still sending its arguments.
    fn read_request(stream: &mut TcpStream) -> String {
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut head).unwrap(), 0);
        }
        let head = head.to_ascii_lowercase();
        assert!(head.contains("x-api-key: only-for-this-recipient\r\n"));
        if head.starts_with("post ") {
            assert!(head.contains("content-type: application/json"));
            let mut body = [0; 8];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(&body, br#"{"id":1}"#);
        }
        head
    }

    fn fixture(status: &str, headers: &str, body: &str, get: bool) -> Result<String, Failure> {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut call = request(format!("http://{}/web", server.local_addr().unwrap()));
        if get {
            call.body = None;
        }
        let response = format!("HTTP/1.1 {status}\r\n{headers}\r\nConnection: close\r\n\r\n{body}");
        let responder = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            assert_eq!(read_request(&mut socket).starts_with("get "), get);
            // Closing the connection early is intentional for errors and caps.
            let _ = socket.write_all(response.as_bytes());
        });
        let result = send(
            call,
            Instant::now() + Duration::from_secs(5),
            &CancelToken::new(),
        );
        responder.join().unwrap();
        result
    }

    #[test]
    fn plain_json_and_reader_text_keep_their_content() {
        let json = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[]}}"#;
        assert_eq!(
            fixture("200 OK", "Content-Type: application/json", json, false).as_deref(),
            Ok(json)
        );
        let page = "# A page\n読める";
        assert_eq!(
            fixture("200 OK", "Content-Type: text/plain", page, true).as_deref(),
            Ok(page)
        );
    }

    #[test]
    fn sse_skips_other_messages_joins_lines_and_flushes_at_eof() {
        let messages = concat!(
            ": hello\r\n\r\n",
            "data: {\"method\":\"notifications/progress\"}\r\n\r\n",
            "data: {\"id\":2,\"result\":{}}\r\n\r\n",
            "data: {\"id\":1,\r\n",
            "data: \"result\":{\"text\":\"🦀\"}}"
        );
        assert_eq!(
            fixture(
                "200 OK",
                "Content-Type: text/event-stream; charset=utf-8",
                messages,
                false
            ),
            Ok("{\"id\":1,\n\"result\":{\"text\":\"🦀\"}}".into())
        );
        let error = r#"{"id":null,"error":{"code":-32000}}"#;
        assert_eq!(
            fixture(
                "200 OK",
                "Content-Type: text/event-stream",
                &format!("data: {error}\n\n"),
                false
            )
            .as_deref(),
            Ok(error)
        );
    }

    #[test]
    fn malformed_and_mismatched_responses_are_not_successes() {
        for body in [
            "",
            "bad JSON",
            r#"{"id":2,"result":{}}"#,
            r#"{"id":1}"#,
            r#"{"id":1,"error":"requires_auth"}"#,
            r#"{"id":1,"result":{},"error":{}}"#,
            r#"{"id":1,"method":"ping","result":{}}"#,
        ] {
            assert_eq!(
                fixture("200 OK", "Content-Type: application/json", body, false),
                Err(Failure::InvalidResponse)
            );
        }
        assert_eq!(
            fixture(
                "200 OK",
                "Content-Type: text/event-stream",
                "event: ping\n\n",
                false
            ),
            Err(Failure::InvalidResponse)
        );
    }

    #[test]
    fn status_carries_a_safe_reason_and_never_the_reflected_key() {
        for (status, expected) in [
            ("401 Unauthorized", Failure::Auth),
            ("403 Forbidden", Failure::Rejected),
            ("511 Network Authentication Required", Failure::Auth),
            ("429 Too Many Requests", Failure::RateLimited(Some(17))),
            ("502 Bad Gateway", Failure::Temporary),
            ("302 Found", Failure::Rejected),
        ] {
            assert_eq!(
                fixture(
                    status,
                    "Retry-After: 17\r\nLocation: /elsewhere",
                    "only-for-this-recipient",
                    false
                ),
                Err(expected)
            );
        }
    }

    #[test]
    fn unadvertised_json_and_sse_bodies_are_bounded_across_chunks_and_events() {
        let body = ": padded event\n\n".repeat(4 * 1024 * 1024 / 16 + 1);
        for headers in [
            "Content-Type: application/json",
            "Content-Type: text/event-stream",
        ] {
            assert_eq!(
                fixture("200 OK", headers, &body, false),
                Err(Failure::TooLarge)
            );
        }
    }

    #[test]
    fn no_dispatch_after_cancellation_or_deadline() {
        let cancel = CancelToken::new();
        assert_eq!(
            send(request("invalid".into()), Instant::now(), &cancel),
            Err(Failure::Timeout)
        );
        cancel.cancel();
        assert_eq!(
            send(
                request("invalid".into()),
                Instant::now() + Duration::from_secs(5),
                &cancel
            ),
            Err(Failure::Cancelled)
        );
    }

    #[test]
    fn a_tls_protocol_failure_is_not_an_invitation_to_contact_another_provider() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let call = request(format!("https://{}/web", server.local_addr().unwrap()));
        let reader = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let mut record = [0; 5];
            socket.read_exact(&mut record).unwrap();
            let length = u16::from_be_bytes([record[3], record[4]]);
            socket
                .read_exact(&mut vec![0; usize::from(length)])
                .unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        });
        let result = send(
            call,
            Instant::now() + Duration::from_secs(5),
            &CancelToken::new(),
        );
        reader.join().unwrap();
        assert_eq!(result, Err(Failure::Rejected));
    }

    #[test]
    fn cancelling_an_open_response_drops_the_connection() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let call = request(format!("http://{}/web", server.local_addr().unwrap()));
        let cancel = CancelToken::new();
        let token = cancel.clone();
        let reader = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            read_request(&mut socket);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{")
                .unwrap();
            token.cancel();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            match socket.read(&mut [0]) {
                Ok(0) => (),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
                other => panic!("request still open: {other:?}"),
            }
        });
        assert_eq!(
            send(call, Instant::now() + Duration::from_secs(5), &cancel),
            Err(Failure::Cancelled)
        );
        reader.join().unwrap();
    }
}
