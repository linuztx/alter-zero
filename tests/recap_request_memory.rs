//! A recap on the input loop can excerpt both ends of a large exchange
//! without escaping the entire paste or joining the whole reply
//! (`docs/slash-commands/recap.md`, `docs/performance/memory.md`).
//!
//! The peak includes temporary copies already freed when the request returns.
//! Keep this test alone in its binary because the reading is process-wide.

use alter_zero::app::{App, HistoryItem, Message, Role};
use alter_zero::recap::RECAP_SYSTEM_PROMPT;

fn peak_kib() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    value.split_whitespace().next()?.parse().ok()
}

fn message(role: Role, text: String) -> HistoryItem {
    HistoryItem::Message(Message {
        role,
        text,
        timestamp: String::new(),
        images: Vec::new(),
    })
}

#[test]
fn a_recap_excerpts_a_large_paste_and_segmented_reply_without_copying_them_whole() {
    // Move the buffers straight into history so no temporary copy raises
    // the baseline or leaves a spare allocation for the request to reuse.
    let mut app = App::new();
    let mut paste = "&".repeat(4 * 1024 * 1024);
    paste.replace_range(..1, "<");
    paste.replace_range(paste.len() - 1.., ">");
    app.history.push(message(Role::User, paste));
    for index in 0..64 {
        if index > 0 {
            app.start_tool("read", "source.rs", None);
            app.end_tool("tool output", true).expect("finished read");
        }
        let part = match index {
            0 => "<",
            63 => ">",
            _ => "x",
        };
        app.history
            .push(message(Role::Assistant, part.repeat(64 * 1024)));
    }

    let before = peak_kib();
    let request = app.begin_recap().expect("a manual recap");
    let after = peak_kib();

    assert!(request.len() + RECAP_SYSTEM_PROMPT.len() <= 32 * 1024);
    assert!(request.starts_with("<user>&lt;&amp;"));
    assert!(request.contains("&amp;&gt;</user>\n<assistant>&lt;"));
    assert!(request.ends_with("&gt;</assistant>"));
    assert_eq!(request.matches("<assistant>").count(), 1);

    let Some((before, after)) = before.zip(after) else {
        eprintln!("no VmHWM — skipping the resident-memory check");
        return;
    };
    let growth = after.saturating_sub(before);
    eprintln!("recapping an 8 MiB exchange raised the peak by {growth} KiB");
    assert!(
        growth < 2 * 1024,
        "a 32 KiB recap request raised the peak by {growth} KiB — was a whole message copied?"
    );
}
