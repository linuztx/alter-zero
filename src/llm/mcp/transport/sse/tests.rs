use std::sync::mpsc;

use serde_json::json;

use super::super::fixture::{
    Heard, LONG, ear, http_fixture, let_go, next_question, open_events, question, wait_closed,
    write_event, write_json, write_status,
};
use super::super::{ANSWERS_AT_ONCE, Transport};
use super::*;

#[test]
fn endpoint_uris_resolve_against_the_stream_url() {
    assert_eq!(
        resolve_endpoint("https://x.test/sse", "/messages?s=1").unwrap(),
        "https://x.test/messages?s=1"
    );
    assert_eq!(
        resolve_endpoint("https://x.test/a/sse", "msgs").unwrap(),
        "https://x.test/a/msgs"
    );
    // Another origin — host, port or scheme — would carry the bearer
    // and the configured headers wherever the stream pointed them.
    for elsewhere in [
        "https://y.test/m",
        "http://x.test/m",
        "https://x.test:8443/m",
    ] {
        let refused = resolve_endpoint("https://x.test/sse", elsewhere).unwrap_err();
        assert!(
            refused.to_string().contains("origin"),
            "{elsewhere}: {refused}"
        );
    }
}

/// A legacy SSE server: the POSTs it gets come out of the receiver, each
/// with its bearer, and what is sent goes down its stream. A POST is taken
/// with a 202, unless `direct` answers it in its body.
struct Fixture {
    transport: Transport,
    posts: mpsc::Receiver<(Value, Option<String>)>,
    /// Dropped, it ends the stream.
    says: mpsc::Sender<Value>,
}

fn sse_server(direct: impl Fn(&Value) -> Option<Value> + Send + Sync + 'static) -> Fixture {
    let (posted, posts) = mpsc::channel();
    let (says, said) = mpsc::channel::<Value>();
    let said = Mutex::new(said);
    let url = http_fixture(move |seen, stream| {
        if seen.method == "POST" {
            let bearer = seen.header("authorization").map(str::to_string);
            let _ = posted.send((seen.body.clone(), bearer));
            match direct(&seen.body) {
                Some(answer) => write_json(stream, "200 OK", "", &answer),
                None => write_status(stream, "202 Accepted"),
            }
            return;
        }
        open_events(stream);
        let _ = std::io::Write::write_all(stream, b"event: endpoint\ndata: /messages?s=1\n\n");
        for message in lock(&said).iter() {
            write_event(stream, &message);
        }
    });
    let transport =
        SseTransport::connect(&url, RemoteHeaders::default(), LONG, &CancelToken::new())
            .expect("connects");
    Fixture {
        transport: Transport::Sse(transport),
        posts,
        says,
    }
}

fn call(t: &Transport, method: &str) -> Result<Value, TransportError> {
    t.request(method, json!({}), LONG, &CancelToken::new())
}

/// Two requests at once, answered down the one stream in the other order.
#[test]
fn each_request_gets_its_own_answer_off_the_stream() {
    let server = sse_server(|_| None);
    let t = &server.transport;
    std::thread::scope(|scope| {
        let calls = [scope.spawn(|| call(t, "a")), scope.spawn(|| call(t, "b"))];
        let mut posts: Vec<Value> = (0..2)
            .map(|_| server.posts.recv_timeout(LONG).expect("posted").0)
            .collect();
        posts.reverse();
        for post in posts {
            let answer = json!({"jsonrpc": "2.0", "id": post["id"], "result": post["method"]});
            server.says.send(answer).expect("the stream is open");
        }
        let answers = calls.map(|call| call.join().expect("no panic"));
        assert_eq!(answers, [Ok(json!("a")), Ok(json!("b"))]);
    });
}

/// A few servers answer in the POST's own body, an error with no id among
/// what they say there.
#[test]
fn an_answer_in_the_posts_body_is_the_requests() {
    let server = sse_server(|body| {
        Some(match body["method"].as_str() {
            Some("fine") => json!({"jsonrpc": "2.0", "id": body["id"], "result": 7}),
            _ => json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "bad"}}),
        })
    });
    assert_eq!(call(&server.transport, "fine"), Ok(json!(7)));
    assert!(matches!(
        call(&server.transport, "not"),
        Err(TransportError::Rpc(error)) if error.message == "bad"
    ));
}

/// What the server asks of us is answered where requests go, with the
/// credentials of now — a `ping` between calls, a question for the user.
#[test]
fn the_servers_own_requests_are_answered() {
    let server = sse_server(|_| None);
    let (ear, hears) = ear();
    server.transport.listen(ear, None);
    server.transport.set_bearer(Some("fresh".to_string()));
    let say = |message: Value| server.says.send(message).expect("the stream is open");
    let answer = || server.posts.recv_timeout(LONG).expect("answered");
    let fresh = Some("Bearer fresh".to_string());
    say(json!({"jsonrpc": "2.0", "id": 0, "method": "ping"}));
    let pong = json!({"jsonrpc": "2.0", "id": 0, "result": {}});
    assert_eq!(answer(), (pong, fresh.clone()));
    say(question("q1"));
    next_question(&hears)
        .1
        .give(Ok(json!({"action": "accept", "content": {}})));
    let (accepted, bearer) = answer();
    assert_eq!((&accepted["id"], bearer), (&json!("q1"), fresh));
    say(json!({"jsonrpc": "2.0", "method": crate::mcp::TOOLS_LIST_CHANGED}));
    let Ok(Heard::Told(method, _)) = hears.recv_timeout(LONG) else {
        panic!("not told");
    };
    assert_eq!(method, crate::mcp::TOOLS_LIST_CHANGED);
}

/// The server is told what was given up, but not of an `initialize`.
#[test]
fn a_request_given_up_on_is_cancelled_on_the_server() {
    let server = sse_server(|_| None);
    let give_up = |method: &str| {
        let cancel = CancelToken::new();
        std::thread::scope(|scope| {
            let asking = scope.spawn(|| server.transport.request(method, json!({}), LONG, &cancel));
            // Not before it is there: that would be nothing to tell of.
            let (request, _) = server.posts.recv_timeout(LONG).expect("the request");
            cancel.cancel();
            let given_up = asking.join().expect("no panic");
            assert_eq!(given_up, Err(TransportError::Cancelled));
            request
        })
    };
    give_up("initialize");
    let request = give_up("tools/call");
    let (cancelled, _) = server.posts.recv_timeout(LONG).expect("told");
    assert_eq!(cancelled["method"], "notifications/cancelled");
    assert_eq!(cancelled["params"]["requestId"], request["id"]);
}

/// Each answer goes out on a connection of its own, and only so many of them
/// are open at a time. The rest wait: none is lost for coming in a burst.
#[test]
fn only_so_many_answers_are_on_their_way_at_once() {
    for hanging in [true, false] {
        let (posted, posts) = mpsc::channel();
        let url = http_fixture(move |seen, stream| {
            if seen.method == "GET" {
                open_events(stream);
                let _ = std::io::Write::write_all(stream, b"event: endpoint\ndata: /messages\n\n");
                for id in 0..5 * ANSWERS_AT_ONCE {
                    write_event(
                        stream,
                        &json!({"jsonrpc": "2.0", "id": id, "method": "ping"}),
                    );
                }
            } else {
                let _ = posted.send(());
                if !hanging {
                    write_status(stream, "202 Accepted");
                    return;
                }
            }
            wait_closed(stream);
        });
        let _t = SseTransport::connect(&url, RemoteHeaders::default(), LONG, &CancelToken::new())
            .expect("connects");
        for _ in 0..if hanging { 1 } else { 5 } * ANSWERS_AT_ONCE {
            posts.recv_timeout(LONG).expect("answered");
        }
        assert!(posts.recv_timeout(Duration::from_millis(100)).is_err());
    }
}

/// The session is over with its stream: whoever waits on it is told, and so
/// is whoever asks after it.
#[test]
fn a_stream_that_ends_ends_the_session() {
    let server = sse_server(|_| None);
    assert!(server.transport.is_alive());
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| call(&server.transport, "tools/call"));
        server.posts.recv_timeout(LONG).expect("posted");
        drop(server.says);
        let ended = waiting.join().expect("no panic").expect_err("no answer");
        assert!(ended.to_string().contains("closed the connection"));
    });
    assert!(!server.transport.is_alive());
}

/// What was asked on the stream is over with it, though whoever shows the
/// question holds the way back to the server.
#[test]
fn a_stream_that_ends_takes_what_was_asked_on_it() {
    let server = sse_server(|_| None);
    let (ear, hears) = ear();
    server.transport.listen(ear, None);
    server.says.send(question("q1")).expect("listening");
    let (_, _reply) = next_question(&hears);
    drop(server.says);
    assert!(let_go(&hears));
}

/// Stopping the connection closes the stream there and then.
#[test]
fn closing_the_connection_closes_the_stream() {
    let (closed, closes) = mpsc::channel();
    let url = http_fixture(move |_, stream| {
        open_events(stream);
        let _ = std::io::Write::write_all(stream, b"event: endpoint\ndata: /messages\n\n");
        let _ = closed.send(wait_closed(stream));
    });
    let t = SseTransport::connect(&url, RemoteHeaders::default(), LONG, &CancelToken::new())
        .expect("connects");
    t.close();
    assert_eq!(closes.recv_timeout(LONG), Ok(true));
}
