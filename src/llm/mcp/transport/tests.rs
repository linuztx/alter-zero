use super::fixture::{Heard, ear};
use super::*;
use crate::mcp::TOOLS_LIST_CHANGED;
use std::sync::mpsc;

/// A connection's ear hears each notification once it is set — and nothing
/// else a server sends, before or after.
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
    let told: Vec<String> = hears
        .try_iter()
        .filter_map(|heard| match heard {
            Heard::Told(method) => Some(method),
            Heard::Missed => None,
        })
        .collect();
    assert_eq!(told, ["notifications/progress", TOOLS_LIST_CHANGED]);
}

/// Only a legacy server may ask: a modern client MUST NOT send responses.
#[test]
fn a_modern_servers_request_gets_no_answer() {
    let inbox = Inbox::default();
    let (sent, answers) = mpsc::channel();
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
    for legacy in [false, true] {
        inbox.take(ping.clone(), legacy, |answer| {
            let _ = sent.send(answer);
        });
        assert_eq!(answers.try_recv().is_ok(), legacy);
    }
}
