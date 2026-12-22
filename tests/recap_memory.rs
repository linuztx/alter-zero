//! Building a recap's request must hold memory in proportion to the
//! **window it sends**, never to the conversation it is built from
//! (`docs/performance/memory.md`, `docs/slash-commands/recap.md`).
//!
//! The app asks for one while it sits idle, in a conversation left open all
//! day. A message escaped whole and then cut would put a copy of a pasted log
//! on the heap of a session at rest, and glibc keeps the pages a spike
//! touched.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it.

use alter_zero::app::{HistoryItem, Message, Role};
use alter_zero::recap::{RECAP_EXCHANGES, RECAP_PROMPT_MAX_BYTES, RecapCause, RecapRequest};

/// A field of `/proc/self/status` in KiB — `None` where `/proc` isn't
/// available (the gate then skips rather than asserting on noise).
fn status_kib(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|l| l.strip_prefix(field))?;
    value
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .trim()
        .parse()
        .ok()
}

/// Reset the process's peak resident set to what is resident now, so the
/// next `VmHWM` reading is the peak of what runs in between (Linux 4.0+).
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// A message of `kib` KiB in the characters that grow most when escaped.
fn message(role: Role, kib: usize) -> HistoryItem {
    const LINE: &str = "if a < b && b > c { log(a & b) }\n";
    HistoryItem::Message(Message {
        role,
        text: LINE.repeat(kib * 1024 / LINE.len()),
        timestamp: String::new(),
        images: Vec::new(),
    })
}

#[test]
fn a_recap_of_pasted_logs_holds_its_window_not_the_logs() {
    const TEXT_KIB: usize = 2 * 1024;
    const BOUND_KIB: usize = 512;
    // A whole window of them, and each far past what is kept of it.
    let history: Vec<HistoryItem> = (0..RECAP_EXCHANGES)
        .flat_map(|_| {
            [
                message(Role::User, TEXT_KIB),
                message(Role::Assistant, TEXT_KIB),
            ]
        })
        .collect();

    let before = status_kib("VmRSS");
    let (Some(before), true) = (before, reset_peak()) else {
        eprintln!("skipping: no /proc/self/status or clear_refs here");
        return;
    };
    let request =
        RecapRequest::new(RecapCause::Away, &history, None, None).expect("something to recap");
    let grew = status_kib("VmHWM")
        .expect("read above")
        .saturating_sub(before);

    let sent = request.prompt().len();
    eprintln!("a {sent}-byte request over 32 MiB of messages: {grew} KiB above the start");
    assert!(
        (RECAP_PROMPT_MAX_BYTES / 2..=RECAP_PROMPT_MAX_BYTES).contains(&sent),
        "a full window: {sent} bytes"
    );
    assert!(
        grew < BOUND_KIB,
        "a {sent}-byte request raised the peak by {grew} KiB, over messages of \
         {TEXT_KIB} KiB each (the bound is {BOUND_KIB} KiB): one of them was copied whole"
    );
}
