//! A recap's request must cost memory in proportion to what it sends — at
//! most 28 KiB of conversation — not to how long a message in the
//! conversation is (`docs/sessions/recap.md`, `docs/performance/memory.md`).
//!
//! `RecapRequest::new` runs on the input loop. It escaped every message
//! whole before cutting it to the budget: a 4 MiB paste of `<` became a
//! 16 MiB escaped copy, plus the intermediates of three chained replaces and
//! the tagged and joined copies after them, before all but 28 KiB was thrown
//! away. A message is cut first now, and only what is kept is escaped.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it. It reads the peak (`VmHWM`),
//! since glibc hands a large block straight back to the kernel when it is
//! freed. It skips where `/proc` is absent.

use alter_zero::recap::{RECAP_HISTORY_MAX_BYTES, RecapRequest, Speaker};

/// The process's peak resident set in KiB.
fn peak_kib() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    value.trim().trim_end_matches(" kB").trim().parse().ok()
}

#[test]
fn a_huge_message_costs_what_the_request_keeps() {
    if peak_kib().is_none() {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    }
    // Every byte escapes to four: the worst a message can be.
    let pasted = "<".repeat(4 * 1024 * 1024);
    let before = peak_kib().expect("peak");
    let request = RecapRequest::new(
        1,
        [
            (Speaker::User, pasted.as_str()),
            (Speaker::Assistant, "Read it."),
        ],
    )
    .expect("a request");
    let growth = peak_kib().expect("peak").saturating_sub(before);
    assert!(request.conversation().len() <= RECAP_HISTORY_MAX_BYTES);
    eprintln!("a 4 MiB message raised the peak resident set by {growth} KiB");
    assert!(
        growth < 1024,
        "a request holding at most {RECAP_HISTORY_MAX_BYTES} bytes raised the peak resident \
         set by {growth} KiB — the message is being escaped before it is cut"
    );
}
