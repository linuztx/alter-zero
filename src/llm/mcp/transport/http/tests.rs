use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

use serde_json::json;

use super::super::fixture::{
    Heard, LONG, ear, http_fixture, let_go, next_question, open_events, question, result_for,
    wait_closed, write_event, write_events, write_json, write_status,
};
use super::super::{ANSWERS_AT_ONCE, MAX_MESSAGE_BYTES, Transport};
use super::*;
use crate::stream::CancelToken;

fn legacy_http(url: String) -> Transport {
    Transport::Http(HttpTransport::new(url, RemoteHeaders::default()))
}

/// A legacy connection with a session open.
fn in_session(url: String) -> Transport {
    let http = HttpTransport::new(url, RemoteHeaders::default());
    http.wire.terms().session = Some("s1".to_string());
    Transport::Http(http)
}

fn modern_http(url: String) -> Transport {
    let http = HttpTransport::new(url, RemoteHeaders::default());
    http.set_modern(crate::mcp::PROTOCOL_VERSION);
    Transport::Http(http)
}

fn call(t: &Transport, method: &str, params: Value) -> Result<Value, TransportError> {
    t.request(method, params, LONG, &CancelToken::new())
}

/// Nothing but the call's own budget limits how long a tool may take.
#[test]
fn a_slow_answer_gets_the_whole_budget_the_call_was_given() {
    let url = http_fixture(|seen, stream| {
        std::thread::sleep(Duration::from_millis(1500));
        write_json(
            stream,
            "200 OK",
            "",
            &result_for(seen, json!({"slow": true})),
        );
    });
    let t = legacy_http(url);
    let answer = t
        .request(
            "tools/call",
            json!({}),
            Duration::from_secs(6),
            &CancelToken::new(),
        )
        .expect("waited the call's own budget");
    assert_eq!(answer, json!({"slow": true}));
}

/// A notification's 2xx is acceptance whatever its body says — a
/// server answering `{}` or `OK` used to fail the whole handshake.
#[test]
fn a_notification_is_accepted_whatever_the_body() {
    let url = http_fixture(|_, stream| {
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK",
        );
    });
    let t = legacy_http(url);
    t.notify(
        "notifications/initialized",
        Value::Null,
        Duration::from_secs(5),
        &CancelToken::new(),
    )
    .expect("accepted");
}

/// Only 400/404/405 without a modern error body is the spec's cue to try
/// the legacy transport; a 403 is the server's answer, and a 403 asking
/// for more scope is an authentication state.
#[test]
fn a_forbidden_answer_is_never_read_as_a_legacy_server() {
    let url = http_fixture(|seen, stream| {
        let extra = if seen.rpc_method() == "tools/call" {
            "WWW-Authenticate: Bearer error=\"insufficient_scope\", scope=\"files:write\"\r\n"
        } else {
            ""
        };
        let _ = stream.write_all(
            format!("HTTP/1.1 403 Forbidden\r\n{extra}Content-Length: 6\r\nConnection: close\r\n\r\ndenied")
                .as_bytes(),
        );
    });
    let t = legacy_http(url);
    let cancel = CancelToken::new();
    match t.request("initialize", json!({}), Duration::from_secs(5), &cancel) {
        Err(TransportError::Failed(detail)) => assert!(detail.contains("403"), "{detail}"),
        other => panic!("unexpected: {other:?}"),
    }
    match t.request("tools/call", json!({}), Duration::from_secs(5), &cancel) {
        Err(TransportError::NeedsAuth(Some(challenge))) => {
            assert!(challenge.contains("insufficient_scope"), "{challenge}");
        }
        other => panic!("unexpected: {other:?}"),
    }
}

/// A legacy (2025-11-25) server may `ping` mid-call on the response
/// stream and wait for the answer before sending its result — JSON-RPC's
/// "MUST reply". Unanswered, the call sat out its whole deadline.
#[test]
fn a_legacy_ping_on_the_response_stream_is_answered() {
    let (pinged_tx, pinged_rx) = mpsc::channel::<()>();
    let pinged_rx = Arc::new(Mutex::new(pinged_rx));
    let url = http_fixture(move |seen, stream| {
        if seen.method == "POST" && seen.body.get("result").is_some() {
            // The client's answer to our ping: 202, and wake the call.
            assert_eq!(seen.body["id"], json!("ping-1"));
            assert_eq!(seen.header("mcp-session-id"), Some("s1"));
            let _ = pinged_tx.send(());
            write_status(stream, "202 Accepted");
            return;
        }
        open_events(stream);
        let ping = json!({"jsonrpc": "2.0", "id": "ping-1", "method": "ping"});
        write_event(stream, &ping);
        let answered = pinged_rx
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
        if answered.is_ok() {
            let done = result_for(seen, json!({"after": "ping"}));
            write_event(stream, &done);
        }
    });
    let t = in_session(url);
    let answer = t
        .request(
            "tools/call",
            json!({}),
            Duration::from_secs(8),
            &CancelToken::new(),
        )
        .expect("answered");
    assert_eq!(answer, json!({"after": "ping"}));
}

/// 2026-07-28 removed stream resumption: "a broken response stream
/// loses the in-flight request; clients MUST re-issue it as a new
/// request with a new request ID".
#[test]
fn a_broken_modern_stream_is_reissued_under_a_new_id() {
    let attempts = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen_ids = Arc::clone(&attempts);
    let url = http_fixture(move |seen, stream| {
        let mut ids = seen_ids.lock().unwrap();
        ids.push(seen.body["id"].clone());
        open_events(stream);
        if ids.len() > 1 {
            let done = result_for(seen, json!({"second": true}));
            write_event(stream, &done);
        }
        // The first stream just ends, though it said where.
        let _ = stream.write_all(b"id: s-1\nretry: 10\ndata: \n\n");
    });
    let t = modern_http(url);
    let answer = t
        .request(
            "tools/call",
            json!({"name": "x"}),
            Duration::from_secs(5),
            &CancelToken::new(),
        )
        .expect("re-issued");
    assert_eq!(answer, json!({"second": true}));
    let ids = attempts.lock().unwrap();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

/// 2025-11-25 lets a server close a call's stream before its answer, so that
/// a long call holds no connection: the client asks for the rest after the
/// last event it had, once the wait the server named is over.
#[test]
fn a_legacy_answer_is_fetched_once_its_stream_is_closed() {
    let (asked, asks) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        let place = seen.header("last-event-id").map(str::to_string);
        assert_eq!(seen.header("mcp-session-id"), Some("s1"));
        let _ = asked.send((seen.method.clone(), place.clone()));
        open_events(stream);
        let _ = match place.as_deref() {
            None => stream.write_all(b"id: c-1\nretry: 200\ndata: \n\n"),
            // Not done yet, and the wait it named still stands.
            Some("c-1") => stream.write_all(b"id: c-3\ndata: \n\n"),
            Some(_) => {
                let done = json!({"jsonrpc": "2.0", "id": 1, "result": {"done": true}});
                stream.write_all(format!("data: {done}\n\n").as_bytes())
            }
        };
    });
    let started = Instant::now();
    let answer = call(&in_session(url), "tools/call", json!({"name": "x"}));
    assert_eq!(answer, Ok(json!({"done": true})));
    assert!(started.elapsed() >= Duration::from_millis(400), "too soon");
    let asks: Vec<_> = asks.try_iter().collect();
    let asks: Vec<_> = asks
        .iter()
        .map(|(method, place)| (method.as_str(), place.as_deref()))
        .collect();
    assert_eq!(
        asks,
        [("POST", None), ("GET", Some("c-1")), ("GET", Some("c-3"))]
    );
}

/// A moment in which the server can't be reached costs no answer.
#[test]
fn a_legacy_answer_is_asked_for_again_when_the_server_is_away() {
    let gets = AtomicU64::new(0);
    let url = http_fixture(move |seen, stream| {
        if seen.method == "GET" && gets.fetch_add(1, Ordering::SeqCst) < 2 {
            return write_status(stream, "503 Service Unavailable");
        }
        open_events(stream);
        if seen.method == "GET" {
            let done = json!({"jsonrpc": "2.0", "id": 1, "result": {"done": true}});
            write_event(stream, &done);
        } else {
            let _ = stream.write_all(b"id: c-1\ndata: \n\n");
        }
    });
    let answer = call(&legacy_http(url), "tools/call", json!({"name": "x"}));
    assert_eq!(answer, Ok(json!({"done": true})));
}

/// What a call fails with whose answer never came.
fn lost() -> TransportError {
    TransportError::Failed("the event stream ended before the response arrived".to_string())
}

/// It is lost with a server that gives no later stream, that never said
/// where its first one stopped, or that never comes to the answer. The call
/// itself is never made again: it may have done its work.
#[test]
fn a_legacy_answer_that_cannot_be_fetched_is_reported_lost() {
    let refused = "405 Method Not Allowed";
    let expired = "404 Not Found";
    for (first, then, gets) in [
        ("id: c-1\ndata: \n\n", Some(refused), 1),
        ("id: c-1\ndata: \n\n", Some(expired), 1),
        ("id: c-1\ndata: \n\n", Some("401 Unauthorized"), 1),
        ("id: c-1\ndata: \n\n", None, 4),
        ("retry: 10\ndata: \n\n", None, 0),
    ] {
        let (asked, asks) = mpsc::channel();
        let url = http_fixture(move |seen, stream| {
            let _ = asked.send(seen.method.clone());
            match then.filter(|_| seen.method == "GET") {
                Some(status) => write_status(stream, status),
                None => write_events(stream, first),
            }
        });
        let answer = call(&in_session(url), "tools/call", json!({"name": "x"}));
        assert_eq!(answer, Err(lost()));
        let asks: Vec<String> = asks.try_iter().collect();
        assert_eq!(asks.iter().filter(|m| *m == "POST").count(), 1, "{then:?}");
        assert_eq!(asks.len(), 1 + gets, "{then:?}");
    }
}

/// A place the server takes back is none to go on from. Asked for what came
/// after it all the same, the server would say again what it said already.
#[test]
fn a_place_the_server_takes_back_is_not_gone_on_from() {
    let (asked, asks) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        let _ = asked.send(seen.header("last-event-id").map(str::to_string));
        let events = match seen.method.as_str() {
            "POST" => "id: c-1\ndata: \n\n",
            _ => "id:\ndata: \n\n",
        };
        write_events(stream, events);
    });
    let answer = call(&in_session(url), "tools/call", json!({"name": "x"}));
    assert_eq!(answer, Err(lost()));
    let places: Vec<Option<String>> = asks.try_iter().collect();
    assert_eq!(places, [None, Some("c-1".to_string())]);
}

/// `retry: 0` is no leave to ask without a pause, and the call's own time is
/// all that such a server gets.
#[test]
fn a_server_that_names_no_wait_is_not_hammered() {
    let (asked, asks) = mpsc::channel();
    let url = http_fixture(move |_, stream| {
        let _ = asked.send(Instant::now());
        write_events(stream, "id: c-1\nretry: 0\ndata: \n\n");
    });
    let answer = legacy_http(url).request(
        "tools/call",
        json!({"name": "x"}),
        Duration::from_millis(550),
        &CancelToken::new(),
    );
    assert_eq!(answer, Err(TransportError::Timeout));
    let asks: Vec<Instant> = asks.try_iter().collect();
    for two in asks.windows(2) {
        let pause = two[1].duration_since(two[0]);
        assert!(pause >= RESUME_LEAST_PAUSE, "asked again after {pause:?}");
    }
}

/// A redirect to another origin is not followed: the configured headers
/// (an API key, say) ride every MCP request, and reqwest only strips
/// `Authorization` on a cross-host hop.
#[test]
fn a_redirect_to_another_origin_is_not_followed() {
    let elsewhere = http_fixture(|seen, _stream| {
        panic!("followed the redirect with {:?}", seen.header("x-api-key"));
    });
    let url = http_fixture(move |_, stream| {
        let _ = stream.write_all(
            format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {elsewhere}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        );
    });
    let t = Transport::Http(HttpTransport::new(
        url,
        RemoteHeaders {
            headers: BTreeMap::from([("X-Api-Key".to_string(), "secret".to_string())]),
            bearer: None,
        },
    ));
    match t.request(
        "tools/list",
        json!({}),
        Duration::from_secs(5),
        &CancelToken::new(),
    ) {
        Err(TransportError::Failed(detail)) => assert!(detail.contains("307"), "{detail}"),
        other => panic!("unexpected: {other:?}"),
    }
}

/// An event that gathers `data:` lines past the message cap, with no
/// blank line to end it, fails the request the way a line past the cap
/// does — rather than being held while it grows.
#[test]
fn an_event_past_the_message_cap_fails_the_request() {
    let url = http_fixture(|_, stream| {
        open_events(stream);
        let line = format!("data: {}\n", "x".repeat(64 * 1024));
        for _ in 0..=MAX_MESSAGE_BYTES / (64 * 1024) {
            if stream.write_all(line.as_bytes()).is_err() {
                return;
            }
        }
        let _ = stream.write_all(b"\n");
    });
    let t = legacy_http(url);
    match t.request(
        "tools/call",
        json!({}),
        Duration::from_secs(20),
        &CancelToken::new(),
    ) {
        Err(TransportError::Failed(detail)) => {
            assert_eq!(detail, "a message from the server is over 16 MB");
        }
        other => panic!("unexpected: {other:?}"),
    }
}

/// Requests wait beside each other: the first is only answered once the
/// second has been.
#[test]
fn a_quick_request_is_answered_while_a_slow_one_waits() {
    let (quick_done, waits) = mpsc::channel();
    let waits = Mutex::new(waits);
    let url = http_fixture(move |seen, stream| {
        if seen.rpc_method() == "slow" {
            let _ = lock(&waits).recv_timeout(LONG);
        }
        write_json(
            stream,
            "200 OK",
            "",
            &result_for(seen, seen.body["method"].clone()),
        );
    });
    let t = legacy_http(url);
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| call(&t, "slow", json!({})));
        assert_eq!(call(&t, "quick", json!({})), Ok(json!("quick")));
        quick_done.send(()).expect("the slow one waits");
        assert_eq!(slow.join().expect("no panic"), Ok(json!("slow")));
    });
}

/// Esc reaches the server: its connection is closed there and then, before
/// it answered or in the middle of the stream it answers on — how
/// streamable HTTP cancels a request.
#[test]
fn a_request_given_up_on_closes_its_connection() {
    let (closed, closes) = mpsc::channel();
    let (started, starts) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        if seen.body["params"]["name"] == "streams" {
            open_events(stream);
            let progress = json!({"jsonrpc": "2.0", "method": "notifications/progress"});
            write_event(stream, &progress);
        }
        let _ = started.send(());
        let _ = closed.send(wait_closed(stream));
    });
    let t = &modern_http(url);
    for name in ["silent", "streams"] {
        let cancel = CancelToken::new();
        std::thread::scope(|scope| {
            let call =
                scope.spawn(|| t.request("tools/call", json!({"name": name}), LONG, &cancel));
            starts.recv_timeout(LONG).expect("the server has it");
            cancel.cancel();
            assert_eq!(
                call.join().expect("no panic"),
                Err(TransportError::Cancelled)
            );
        });
        assert_eq!(closes.recv_timeout(LONG), Ok(true), "{name}");
    }
}

/// A server before 2026-07-28 does not take a closed connection for a
/// cancelled request: it is told.
#[test]
fn a_legacy_server_is_told_what_was_given_up() {
    let (tell, told) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        if seen.rpc_method() == "notifications/cancelled" {
            let _ = tell.send((
                seen.body["params"].clone(),
                seen.header("mcp-session-id").map(str::to_string),
            ));
            write_status(stream, "202 Accepted");
        } else {
            wait_closed(stream);
        }
    });
    let t = in_session(url);
    let given_up = t.request(
        "tools/call",
        json!({}),
        Duration::from_millis(100),
        &CancelToken::new(),
    );
    assert_eq!(given_up, Err(TransportError::Timeout));
    let (params, session) = told.recv_timeout(LONG).expect("told");
    assert_eq!(params["requestId"], 1);
    assert_eq!(session.as_deref(), Some("s1"));
}

/// The request-metadata headers name what each request is about, a task by
/// its id (the tasks extension's MUST).
#[test]
fn a_modern_request_says_what_it_is_about() {
    let (saw, sees) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        let said = |name| seen.header(name).map(str::to_string);
        let _ = saw.send((said("mcp-method"), said("mcp-name")));
        write_json(stream, "200 OK", "", &result_for(seen, json!({})));
    });
    let t = modern_http(url);
    let named = |method: &str, params: Value| {
        call(&t, method, params).expect("answered");
        let (said, name) = sees.recv_timeout(LONG).expect("seen");
        assert_eq!(said.as_deref(), Some(method));
        name
    };
    for method in ["tasks/get", "tasks/update", "tasks/cancel"] {
        let name = named(method, json!({"taskId": "t-1"}));
        assert_eq!(name.as_deref(), Some("t-1"), "{method}");
    }
    let uri = "file:///a.txt";
    let name = named("resources/read", json!({"uri": uri}));
    assert_eq!(name.as_deref(), Some(uri));
    let name = named("prompts/get", json!({"name": "brief"}));
    assert_eq!(name.as_deref(), Some("brief"));
    assert_eq!(named("skills/get", json!({"uri": "skill://a"})), None);
    assert_eq!(named("tools/list", json!({})), None);
}

/// A legacy server that has forgotten every session until `initialize`
/// opens another, `opens` deciding whether that works.
fn restarted(
    opens: impl Fn(usize) -> bool + Send + Sync + 'static,
) -> (Transport, Arc<Mutex<usize>>) {
    let initialized = Arc::new(Mutex::new(0));
    let count = Arc::clone(&initialized);
    let url = http_fixture(move |seen, stream| match seen.rpc_method() {
        "initialize" => {
            assert_eq!(seen.header("mcp-session-id"), None, "it opens one");
            let mut count = lock(&count);
            *count += 1;
            if opens(*count) {
                let extra = "Mcp-Session-Id: s2\r\n";
                write_json(stream, "200 OK", extra, &result_for(seen, json!({})));
            } else {
                write_status(stream, "403 Forbidden");
            }
        }
        "notifications/initialized" => write_status(stream, "202 Accepted"),
        _ if seen.header("mcp-session-id") == Some("s2") => {
            write_json(stream, "200 OK", "", &result_for(seen, json!("replayed")));
        }
        _ => write_status(stream, "404 Not Found"),
    });
    (in_session(url), initialized)
}

/// The requests a server restart catches open one new session between them.
#[test]
fn an_expired_session_is_renewed_once() {
    let (t, initialized) = restarted(|_| true);
    std::thread::scope(|scope| {
        let calls: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| call(&t, "tools/call", json!({}))))
            .collect();
        for call in calls {
            assert_eq!(call.join().expect("no panic"), Ok(json!("replayed")));
        }
    });
    assert_eq!(*lock(&initialized), 1);
}

/// A server that is not up yet must not cost the connection: the next
/// request tries for a session again.
#[test]
fn a_session_that_would_not_open_is_asked_for_again() {
    let (t, _) = restarted(|count| count > 1);
    let refused = call(&t, "tools/call", json!({})).expect_err("no session yet");
    assert!(refused.to_string().contains("403"), "{refused}");
    assert_eq!(call(&t, "tools/call", json!({})), Ok(json!("replayed")));
}

/// A legacy server asks the user something before it answers the call: the
/// answer goes back in the same session, and the time the user took is not
/// the call's.
#[test]
fn a_question_mid_call_is_put_to_the_user() {
    let (answered, answers) = mpsc::channel();
    let answers = Mutex::new(answers);
    let url = http_fixture(move |seen, stream| {
        if seen.method == "GET" {
            write_status(stream, "405 Method Not Allowed");
        } else if seen.rpc_method().is_empty() {
            assert_eq!(seen.header("mcp-session-id"), Some("s1"));
            let _ = answered.send(seen.body.clone());
            write_status(stream, "202 Accepted");
        } else {
            open_events(stream);
            write_event(stream, &question("q1"));
            if let Ok(answer) = lock(&answers).recv_timeout(LONG) {
                write_event(stream, &result_for(seen, answer));
            }
        }
    });
    let t = in_session(url);
    let (ear, hears) = ear();
    t.listen(ear, None);
    std::thread::scope(|scope| {
        let call = scope.spawn(|| {
            t.request(
                "tools/call",
                json!({}),
                Duration::from_millis(1500),
                &CancelToken::new(),
            )
        });
        let (asked, reply) = next_question(&hears);
        assert_eq!(asked.params["message"], "Sure?");
        // The user takes longer than the call was given.
        std::thread::sleep(Duration::from_millis(1700));
        reply.give(Ok(json!({"action": "accept", "content": {}})));
        let answer = call.join().expect("no panic").expect("answered");
        assert_eq!(answer["id"], "q1");
        assert_eq!(answer["result"]["action"], "accept");
    });
}

/// A legacy server that makes `asks` requests at once, in the middle of a
/// call, and leaves every answer hanging or takes it. What is counted is the
/// answers that came.
fn asks_at_once(asks: usize, hanging: bool) -> mpsc::Receiver<()> {
    let (posted, posts) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        if seen.rpc_method().is_empty() {
            let _ = posted.send(());
            if hanging {
                wait_closed(stream);
            } else {
                write_status(stream, "202 Accepted");
            }
            return;
        }
        open_events(stream);
        for id in 0..asks {
            write_event(
                stream,
                &json!({"jsonrpc": "2.0", "id": id, "method": "ping"}),
            );
        }
        write_event(stream, &result_for(seen, json!({})));
    });
    assert_eq!(
        call(&in_session(url), "tools/call", json!({})),
        Ok(json!({}))
    );
    posts
}

/// Each answer goes out on a connection of its own, and only so many of them
/// are open at a time. The rest wait: none is lost for coming in a burst.
#[test]
fn only_so_many_answers_are_on_their_way_at_once() {
    let hang = asks_at_once(5 * ANSWERS_AT_ONCE, true);
    for _ in 0..ANSWERS_AT_ONCE {
        hang.recv_timeout(LONG).expect("answered");
    }
    assert!(hang.recv_timeout(Duration::from_millis(100)).is_err());
    let taken = asks_at_once(5 * ANSWERS_AT_ONCE, false);
    for _ in 0..5 * ANSWERS_AT_ONCE {
        taken.recv_timeout(LONG).expect("answered");
    }
}

/// What a legacy server says on no request's stream it says on one of its
/// own, which is there for it from the start.
#[test]
fn a_legacy_servers_own_stream_is_heard() {
    let url = http_fixture(|seen, stream| {
        assert_eq!(seen.method, "GET");
        assert_eq!(seen.header("mcp-session-id"), Some("s1"));
        open_events(stream);
        let changed = json!({"jsonrpc": "2.0", "method": crate::mcp::TOOLS_LIST_CHANGED});
        write_event(stream, &changed);
        write_event(stream, &question("q1"));
        wait_closed(stream);
    });
    let t = in_session(url);
    let (ear, hears) = ear();
    t.listen(ear, None);
    let Ok(Heard::Told(method, _)) = hears.recv_timeout(LONG) else {
        panic!("not told");
    };
    assert_eq!(method, crate::mcp::TOOLS_LIST_CHANGED);
    assert_eq!(next_question(&hears).0.id, json!("q1"));
}

/// A connection let go of takes what its server asked with it, though
/// whoever shows the question holds the way back to the server.
#[test]
fn a_connection_let_go_of_takes_its_question_with_it() {
    let url = http_fixture(|_, stream| {
        open_events(stream);
        write_event(stream, &question("q1"));
        wait_closed(stream);
    });
    let t = in_session(url);
    let (ear, hears) = ear();
    t.listen(ear, None);
    let (_, _reply) = next_question(&hears);
    drop(t);
    assert!(let_go(&hears));
}

/// What was asked for a call is over with it when no answer came: its
/// stream broke, or the call was given up on. An answer leaves it be, since
/// its server is still there for it.
#[test]
fn a_question_is_over_with_a_call_that_got_no_answer() {
    let url = http_fixture(|seen, stream| {
        if seen.method == "GET" {
            return write_status(stream, "405 Method Not Allowed");
        }
        open_events(stream);
        write_event(stream, &question("q1"));
        match seen.body["params"]["then"].as_str() {
            Some("answer") => write_event(stream, &result_for(seen, json!({}))),
            Some("wait") => _ = wait_closed(stream),
            _ => {}
        }
    });
    let t = in_session(url);
    let (ear, hears) = ear();
    t.listen(ear, None);
    let next = || hears.recv_timeout(LONG).expect("heard");
    let cancel = CancelToken::new();
    for (id, then, answer) in [
        (1, "answer", Ok(json!({}))),
        (2, "break", Err(lost())),
        (3, "wait", Err(TransportError::Cancelled)),
    ] {
        std::thread::scope(|scope| {
            let call =
                scope.spawn(|| t.request("tools/call", json!({"then": then}), LONG, &cancel));
            let Heard::Asked(_, during, _reply) = next() else {
                panic!("{then}: not asked");
            };
            assert_eq!(during, Some(id), "{then}");
            if then == "wait" {
                cancel.cancel();
            }
            assert_eq!(call.join().expect("no panic"), answer, "{then}");
            if answer.is_err() {
                assert!(
                    matches!(next(), Heard::RequestOver(over) if over == id),
                    "{then}"
                );
            }
            assert!(hears.try_recv().is_err(), "{then}");
        });
    }
}

/// A session the server has forgotten takes what it asked with it, whether a
/// request finds out or the stream it talked on.
#[test]
fn what_a_forgotten_session_asked_is_over() {
    for stream_finds_out in [true, false] {
        let streams = AtomicUsize::new(0);
        let url = http_fixture(move |seen, stream| match seen.rpc_method() {
            "initialize" => {
                let extra = "Mcp-Session-Id: s2\r\n";
                write_json(stream, "200 OK", extra, &result_for(seen, json!({})));
            }
            "notifications/initialized" => write_status(stream, "202 Accepted"),
            "" if seen.method == "GET" && streams.fetch_add(1, Ordering::SeqCst) == 0 => {
                open_events(stream);
                write_event(stream, &question("q1"));
                if !stream_finds_out {
                    wait_closed(stream);
                }
            }
            _ if seen.header("mcp-session-id") == Some("s2") => {
                write_json(stream, "200 OK", "", &result_for(seen, json!({})));
            }
            _ => write_status(stream, "404 Not Found"),
        });
        let t = in_session(url);
        let (ear, hears) = ear();
        t.listen(ear, None);
        let (_, _reply) = next_question(&hears);
        if !stream_finds_out {
            assert_eq!(call(&t, "tools/call", json!({})), Ok(json!({})));
        }
        assert!(
            matches!(hears.recv_timeout(LONG), Ok(Heard::SessionOver)),
            "found out by its stream: {stream_finds_out}"
        );
    }
}

/// A request that hears late that its session is gone says nothing of the
/// one another request has opened since.
#[test]
fn a_new_session_outlives_what_is_heard_of_the_old_one() {
    let (go, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let url = http_fixture(move |seen, stream| match seen.rpc_method() {
        "initialize" => {
            let extra = "Mcp-Session-Id: s2\r\n";
            write_json(stream, "200 OK", extra, &result_for(seen, json!({})));
        }
        "tools/call" if seen.header("mcp-session-id") == Some("s2") => {
            open_events(stream);
            write_event(stream, &question("q1"));
            write_event(stream, &result_for(seen, json!({})));
        }
        "tools/call" => {
            if seen.body["params"]["late"] == true {
                let _ = lock(&gate).recv_timeout(LONG);
            }
            write_status(stream, "404 Not Found");
        }
        "notifications/initialized" => write_status(stream, "202 Accepted"),
        _ => write_status(stream, "405 Method Not Allowed"),
    });
    let t = in_session(url);
    let (ear, hears) = ear();
    t.listen(ear, None);
    std::thread::scope(|scope| {
        let late = scope.spawn(|| call(&t, "tools/call", json!({"late": true})));
        assert_eq!(call(&t, "tools/call", json!({})), Ok(json!({})));
        go.send(()).expect("waited for");
        assert_eq!(late.join().expect("no panic"), Ok(json!({})));
    });
    let heard: Vec<Heard> = hears.try_iter().collect();
    assert!(
        matches!(
            heard.as_slice(),
            [Heard::SessionOver, Heard::Asked(..), Heard::Asked(..)]
        ),
        "{}",
        heard.len()
    );
}

/// A server that offers no stream is asked for it once. One that says so
/// with a 404, having no such path, has not forgotten the session.
#[test]
fn a_server_with_no_stream_is_not_asked_again() {
    for none in ["405 Method Not Allowed", "404 Not Found"] {
        let (asked, asks) = mpsc::channel();
        let url = http_fixture(move |seen, stream| {
            if seen.method == "GET" {
                let _ = asked.send(());
                write_status(stream, none);
            } else {
                write_json(stream, "200 OK", "", &result_for(seen, json!({})));
            }
        });
        let t = in_session(url);
        let (ear, hears) = ear();
        t.listen(ear, None);
        asks.recv_timeout(LONG).expect("asked");
        call(&t, "tools/list", json!({})).expect("answered");
        let again = asks.recv_timeout(Duration::from_millis(100));
        assert!(again.is_err(), "{none}");
        assert!(hears.try_recv().is_err(), "{none}: it said nothing");
    }
}

/// A proxy cuts an idle stream every minute, day and night: that has the
/// lists read once, and from then on every few minutes, for every cut since.
#[test]
fn a_stream_cut_over_and_over_has_the_lists_read_now_and_then() {
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    let mut unheard = Unheard::default();
    assert_eq!(unheard.due(at(0)), None, "nothing was missed");
    unheard.cut(at(60));
    assert_eq!(unheard.due(at(61)), Some(at(61) + LISTEN_MIN_LIFE));
    unheard.made_up_for(at(63));
    assert_eq!(unheard.due(at(61)), None);
    let next = at(63) + RELIST_PAUSE;
    for cut in [120, 180, 240, 300] {
        unheard.cut(at(cut));
        assert_eq!(unheard.due(at(cut + 1)), Some(next));
    }
    unheard.made_up_for(next);
    // One that stayed open for long is not waited for.
    let late = next + RELIST_PAUSE * 2;
    unheard.cut(late);
    assert_eq!(unheard.due(late), Some(late + LISTEN_MIN_LIFE));
}

/// One that was away, not only cut off, may have come back with other tools.
#[test]
fn a_server_that_was_away_is_not_waited_for() {
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    let mut unheard = Unheard::default();
    unheard.cut(at(60));
    unheard.made_up_for(at(63));
    unheard.cut(at(70));
    unheard.away(at(71));
    assert_eq!(unheard.due(at(75)), Some(at(75) + LISTEN_MIN_LIFE));
}

/// What a server that promised it all is asked for on its stream.
fn changes() -> Option<Value> {
    Some(json!({"notifications": {"toolsListChanged": true}}))
}

/// Long enough for a word that is not to come.
const A_WHILE: Duration = Duration::from_millis(500);

/// Nobody hears a server while its stream is shut: once another is open, and
/// stays so, what it said in between is known to be missed.
#[test]
fn what_is_said_between_two_streams_is_known_to_be_missed() {
    let given = AtomicUsize::new(0);
    let url = http_fixture(move |_, stream| {
        open_events(stream);
        // The first is cut.
        if given.fetch_add(1, Ordering::Relaxed) > 0 {
            wait_closed(stream);
        }
    });
    let t = modern_http(url);
    let (ear, hears) = ear();
    t.listen(ear, changes());
    assert!(matches!(hears.recv_timeout(LONG), Ok(Heard::Missed)));
    assert!(hears.recv_timeout(A_WHILE).is_err(), "it is known once");
}

/// The lists are read again for what was missed, and a request the server
/// takes has its stream asked for again. One that closes each at once would
/// be asked for its lists for good.
#[test]
fn a_stream_that_never_stays_open_is_no_reason_to_ask_for_more() {
    let (given, gives) = mpsc::channel();
    let url = http_fixture(move |seen, stream| {
        if seen.rpc_method() == "subscriptions/listen" {
            write_events(stream, "");
            let _ = given.send(());
        } else {
            write_json(stream, "200 OK", "", &result_for(seen, json!({})));
        }
    });
    let t = modern_http(url);
    let (ear, hears) = ear();
    t.listen(ear, changes());
    let next = || gives.recv_timeout(LONG).expect("asked for");
    for _ in 0..LISTEN_MAX_FAILURES {
        next();
    }
    for _ in 0..3 {
        call(&t, "tools/list", json!({})).expect("answered");
        next();
    }
    assert!(hears.recv_timeout(A_WHILE).is_err());
}

/// A server that has no stream to give any more was heard until its last one
/// ended, and is not heard again.
#[test]
fn a_server_that_gives_its_last_stream_is_asked_for_its_lists_once_more() {
    let given = AtomicUsize::new(0);
    let url = http_fixture(move |_, stream| {
        if given.fetch_add(1, Ordering::Relaxed) == 0 {
            open_events(stream);
        } else {
            write_status(stream, "405 Method Not Allowed");
        }
    });
    let t = modern_http(url);
    let (ear, hears) = ear();
    t.listen(ear, changes());
    assert!(matches!(hears.recv_timeout(LONG), Ok(Heard::Missed)));
    assert!(hears.recv_timeout(A_WHILE).is_err(), "it is known once");
}

/// An earlier server gets a stream for its questions. One that never said it
/// would tell of a change told of none while it was shut.
#[test]
fn a_server_that_tells_of_no_changes_has_missed_none() {
    let (given, gives) = mpsc::channel();
    let first = AtomicUsize::new(0);
    let url = http_fixture(move |_, stream| {
        open_events(stream);
        let _ = given.send(());
        if first.fetch_add(1, Ordering::Relaxed) > 0 {
            wait_closed(stream);
        }
    });
    let t = in_session(url);
    let (ear, hears) = ear();
    t.listen(ear, None);
    for _ in 0..2 {
        gives.recv_timeout(LONG).expect("asked for");
    }
    assert!(hears.recv_timeout(A_WHILE).is_err());
}

/// A stream the server stopped giving — its token expired — is asked for
/// again once a request gets through, and what was said in between is known
/// to be missed.
#[test]
fn a_stream_refused_for_its_token_comes_back_with_the_next_request() {
    let (opened, opens) = mpsc::channel();
    let (cut, cuts) = mpsc::channel::<()>();
    let cuts = Mutex::new(cuts);
    let url = http_fixture(move |seen, stream| {
        let bearer = seen.header("authorization").map(str::to_string);
        if seen.rpc_method() != "subscriptions/listen" {
            write_json(stream, "200 OK", "", &result_for(seen, json!({})));
            return;
        }
        let _ = opened.send(bearer.clone());
        match bearer.as_deref() {
            Some("Bearer new") => {
                open_events(stream);
                wait_closed(stream);
            }
            // The first is taken, and cut; the one after it is refused.
            None => {
                open_events(stream);
                let _ = lock(&cuts).recv_timeout(LONG);
            }
            Some(_) => write_status(stream, "401 Unauthorized"),
        }
    });
    let t = modern_http(url);
    let (ear, hears) = ear();
    t.listen(
        ear,
        Some(json!({"notifications": {"toolsListChanged": true}})),
    );
    let next = || opens.recv_timeout(LONG).expect("asked for");
    assert_eq!(next(), None);
    t.set_bearer(Some("old".to_string()));
    cut.send(()).expect("it is open");
    assert_eq!(next().as_deref(), Some("Bearer old"));
    // Refused, and left alone until there is reason to ask.
    assert!(opens.recv_timeout(Duration::from_millis(100)).is_err());
    t.set_bearer(Some("new".to_string()));
    call(&t, "tools/list", json!({})).expect("answered");
    assert_eq!(next().as_deref(), Some("Bearer new"));
    assert!(matches!(hears.recv_timeout(LONG), Ok(Heard::Missed)));
}
