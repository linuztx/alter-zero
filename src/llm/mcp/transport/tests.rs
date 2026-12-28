use super::fixture::{Heard, LONG, ear, question};
use super::*;
use std::sync::mpsc;

/// A legacy server's own request, off its message.
fn asked(message: &Value) -> ServerRequest {
    crate::mcp::server_request(&message.to_string()).expect("a request")
}

/// A connection's ear hears each notification this client does something
/// about, once it is set — and nothing else a server sends, before or after.
#[test]
fn an_ear_hears_what_a_server_says_once_it_is_there() {
    let ears = Ears::default();
    let changed = json!({"jsonrpc": "2.0", "method": TOOLS_LIST_CHANGED}).to_string();
    assert!(ears.tell(&changed), "a notification is nobody else's");
    let (ear, hears) = ear();
    ears.set(ear);
    for not_told in [
        r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
        r#"{"jsonrpc":"2.0","id":"p","method":"ping"}"#,
        "not json",
    ] {
        assert!(!ears.tell(not_told), "{not_told}");
    }
    assert!(ears.tell(r#"{"method":"notifications/progress","params":{"progress":1}}"#));
    assert!(ears.tell(&changed));
    let gone = json!({"jsonrpc": "2.0", "method": CANCELLED, "params": {"requestId": 7}});
    assert!(ears.tell(&gone.to_string()));
    let told: Vec<(String, Value)> = hears
        .try_iter()
        .filter_map(|heard| match heard {
            Heard::Told(method, params) => Some((method, params)),
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        [
            (TOOLS_LIST_CHANGED.to_string(), Value::Null),
            (CANCELLED.to_string(), json!({"requestId": 7})),
        ]
    );
}

/// A question is put to the user, the clock standing still until it is
/// answered; one that is put away, or that nobody is there for, is answered
/// too — a server left waiting would hold its call open for good.
#[test]
fn every_question_is_answered() {
    let (ears, clock) = (Ears::default(), Clock::default());
    let (sent, answers) = mpsc::channel();
    let ask = |message: &Value| {
        let sent = sent.clone();
        ears.ask(asked(message), None, &clock, move |answer, _| {
            let _ = sent.send(answer);
        });
    };
    let put_away = |id: &str| json!({"jsonrpc": "2.0", "id": id, "result": {"action": "cancel"}});

    ask(&json!({"jsonrpc": "2.0", "id": 0, "method": "ping"}));
    assert_eq!(
        answers.try_recv(),
        Ok(json!({"jsonrpc": "2.0", "id": 0, "result": {}}))
    );
    ask(&question("nobody"));
    assert_eq!(answers.try_recv(), Ok(put_away("nobody")));

    let (ear, hears) = ear();
    ears.set(ear);
    let next = || {
        assert!(answers.try_recv().is_err(), "it waits for the user");
        fixture::next_question(&hears).1
    };
    ask(&question("answered"));
    next().give(Ok(json!({"action": "decline"})));
    assert_eq!(
        answers.try_recv(),
        Ok(json!({"jsonrpc": "2.0", "id": "answered", "result": {"action": "decline"}}))
    );
    ask(&question("put away"));
    drop(next());
    assert_eq!(answers.try_recv(), Ok(put_away("put away")));
    ask(&question("taken back"));
    next().withdraw();
    assert!(answers.try_recv().is_err(), "nothing is owed for it");
}

/// A server that asks without end and takes no answer has only so many kept
/// for it. Each that it takes makes room for another.
#[test]
fn answers_a_server_takes_none_of_are_not_kept_without_end() {
    let (ears, clock) = (Ears::default(), Clock::default());
    let (sent, answers) = mpsc::channel();
    let ping = asked(&json!({"jsonrpc": "2.0", "id": 0, "method": "ping"}));
    let ask = |times: usize| {
        for _ in 0..times {
            let sent = sent.clone();
            ears.ask(ping.clone(), None, &clock, move |answer, room| {
                let _ = sent.send((answer, room));
            });
        }
        answers.try_iter().collect::<Vec<_>>()
    };
    assert_eq!(ask(1000).len(), 1000, "a burst is answered in full");
    let mut kept = ask(3 * MAX_ANSWERS);
    assert_eq!(kept.len(), MAX_ANSWERS);
    assert_eq!(ask(1).len(), 0);
    kept.truncate(MAX_ANSWERS - 2);
    assert_eq!(ask(3).len(), 2);
}

#[test]
fn a_question_holds_the_clock_while_it_is_open() {
    let (ears, clock) = (Ears::default(), Clock::default());
    let (ear, hears) = ear();
    ears.set(ear);
    ears.ask(asked(&question("q")), None, &clock, |_, _| {});
    let (_, reply) = fixture::next_question(&hears);
    let cancel = CancelToken::new();
    let budget = Budget::new(Duration::from_millis(5), &clock, &cancel);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(budget.check(), Ok(()));
    reply.give(Ok(Value::Null));
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(budget.check(), Err(TransportError::Timeout));
    // A long one has its time either way.
    assert_eq!(Budget::new(LONG, &clock, &cancel).check(), Ok(()));
}

/// Only a legacy server may ask: a modern client MUST NOT send responses.
#[test]
fn a_modern_servers_request_gets_no_answer() {
    let inbox = Inbox::default();
    let (sent, answers) = mpsc::channel();
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
    for legacy in [false, true] {
        let sent = sent.clone();
        inbox.take(ping.clone(), legacy, move |answer, _| {
            let _ = sent.send(answer);
        });
        assert_eq!(answers.try_recv().is_ok(), legacy);
    }
}
