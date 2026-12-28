//! What the transports' tests share: an HTTP server that says what a test
//! has it say, and an ear that writes down what it hears.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::mcp::ServerRequest;

use super::{ServerEar, ServerReply};

/// Longer than anything a test waits for takes.
pub const LONG: Duration = Duration::from_secs(20);

/// One request a fixture saw.
pub struct Seen {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The JSON-RPC method, empty for an answer or a GET.
    pub fn rpc_method(&self) -> &str {
        self.body["method"].as_str().unwrap_or_default()
    }
}

/// A one-request-per-connection HTTP/1.1 fixture: `respond` gets each
/// request and writes the whole raw response itself (so it can stall,
/// stream, or cut a stream short). Returns the `/mcp` URL.
pub fn http_fixture(respond: impl Fn(&Seen, &mut TcpStream) + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    let respond = Arc::new(respond);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let respond = Arc::clone(&respond);
            std::thread::spawn(move || {
                if let Some(seen) = read_request(&stream) {
                    respond(&seen, &mut stream);
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}/mcp")
}

fn read_request(stream: &TcpStream) -> Option<Seen> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let method = line.split_whitespace().next()?.to_string();
    let mut headers = Vec::new();
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = header.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
            headers.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    let mut body = vec![0u8; length];
    let _ = reader.read_exact(&mut body);
    Some(Seen {
        method,
        headers,
        body: serde_json::from_slice(&body).unwrap_or_default(),
    })
}

pub fn write_json(stream: &mut TcpStream, status: &str, extra: &str, body: &Value) {
    let head = format!("{status}\r\nContent-Type: application/json\r\n{extra}");
    write_whole(stream, &head, &body.to_string());
}

/// An event stream that is over with `events`. It comes as one piece, so
/// that it is a short one on a slow machine too.
pub fn write_events(stream: &mut TcpStream, events: &str) {
    write_whole(
        stream,
        "200 OK\r\nContent-Type: text/event-stream\r\n",
        events,
    );
}

fn write_whole(stream: &mut TcpStream, head: &str, body: &str) {
    let length = body.len();
    let answer =
        format!("HTTP/1.1 {head}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}");
    let _ = stream.write_all(answer.as_bytes());
}

/// An answer with no body: `202 Accepted`, `404 Not Found`.
pub fn write_status(stream: &mut TcpStream, status: &str) {
    let _ = stream.write_all(
        format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes(),
    );
}

/// The head of an event stream, whose events follow ([`write_event`]).
pub fn open_events(stream: &mut TcpStream) {
    let _ = stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
    );
}

pub fn write_event(stream: &mut TcpStream, message: &Value) {
    let _ = stream.write_all(format!("data: {message}\n\n").as_bytes());
    let _ = stream.flush();
}

/// Wait for the client to close `stream`. A client that had not read all it was
/// sent closes with a reset, which is told once: the next read finds an end.
pub fn wait_closed(stream: &mut TcpStream) -> bool {
    let _ = stream.set_read_timeout(Some(LONG));
    match stream.read(&mut [0u8; 16]) {
        Ok(count) => count == 0,
        Err(e) => e.kind() == std::io::ErrorKind::ConnectionReset,
    }
}

pub fn result_for(seen: &Seen, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": seen.body["id"], "result": result})
}

/// A legacy server's question, as its message.
pub fn question(id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "elicitation/create",
        "params": {"message": "Sure?", "requestedSchema": {"type": "object", "properties": {}}},
    })
}

/// What an [`Ear`] heard.
pub enum Heard {
    Told(String, Value),
    Asked(ServerRequest, Option<u64>, ServerReply),
    RequestOver(u64),
    SessionOver,
    Missed,
}

/// An ear that hands on what it hears.
pub struct Ear(Mutex<mpsc::Sender<Heard>>);

/// An ear, and what it hears.
pub fn ear() -> (Arc<Ear>, mpsc::Receiver<Heard>) {
    let (heard, hears) = mpsc::channel();
    (Arc::new(Ear(Mutex::new(heard))), hears)
}

impl Ear {
    fn hears(&self, heard: Heard) {
        let _ = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(heard);
    }
}

impl ServerEar for Ear {
    fn told(&self, method: &str, params: &Value) {
        self.hears(Heard::Told(method.to_string(), params.clone()));
    }

    fn asked(&self, asked: ServerRequest, during: Option<u64>, reply: ServerReply) {
        self.hears(Heard::Asked(asked, during, reply));
    }

    fn request_over(&self, id: u64) {
        self.hears(Heard::RequestOver(id));
    }

    fn session_over(&self) {
        self.hears(Heard::SessionOver);
    }

    fn missed(&self) {
        self.hears(Heard::Missed);
    }
}

/// Does the connection let go of its ear, and of what was asked through it?
pub fn let_go(hears: &mpsc::Receiver<Heard>) -> bool {
    loop {
        match hears.recv_timeout(LONG) {
            Ok(_) => {}
            Err(why) => return why == mpsc::RecvTimeoutError::Disconnected,
        }
    }
}

/// The question an ear is asked next, past anything else it hears.
pub fn next_question(hears: &mpsc::Receiver<Heard>) -> (ServerRequest, ServerReply) {
    loop {
        if let Heard::Asked(asked, _, reply) = hears.recv_timeout(LONG).expect("a question") {
            return (asked, reply);
        }
    }
}
