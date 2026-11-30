//! Resuming a conversation must hold its history once, not three times
//! (`docs/memory.md`, *A resume read the rollout four times*).
//!
//! `/resume`, `--resume` and `--continue` read the rollout file whole into a
//! string, parsed the history out of it, then walked it three times more for
//! its checkpoints, its model and its usage lines — the last walk building a
//! whole second history just to count positions — with the text kept until
//! the end. A long session's rollout is tens of megabytes, and the load ran on
//! the main thread, whose arena keeps its high-water mark. It is now read in
//! one pass, a line at a time, into everything a resume takes.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use std::io::Write;

use alter_zero::app::{App, HistoryItem};
use alter_zero::session::{
    RequestUsage, SessionMeta, item_line, meta_line, parse_checkpoints, parse_model, parse_session,
    parse_usage, read_rollout, usage_line,
};
use alter_zero::stream::TokenUsage;

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

/// The peak a run of `f` adds to the resident set, in bytes.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let before = vm_kb("VmRSS:").expect("rss");
    let out = f();
    let peak = vm_kb("VmHWM:").expect("hwm");
    (out, peak.saturating_sub(before) * 1024)
}

fn output(call: usize) -> String {
    let mut out = String::new();
    let mut line = 0;
    while out.len() < 64 * 1024 {
        out.push_str(&format!("{call:04} line {line:05} of a long build log\n"));
        line += 1;
    }
    out
}

#[test]
fn a_resume_holds_the_history_once() {
    let Some(_) = vm_kb("VmHWM:") else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let dir = std::env::temp_dir().join(format!("alter-zero-resume-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let path = dir.join("rollout.jsonl");
    {
        let meta = SessionMeta {
            id: "resume-memory".into(),
            timestamp: "2026-11-30T00:00:00.000Z".into(),
            cwd: "/tmp".into(),
            model: "stand-in".into(),
            originator: "alter-zero".into(),
            version: "0.0.0".into(),
        };
        let stamp = "2026-11-30T00:00:00.000Z";
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path).expect("the file"));
        writeln!(file, "{}", meta_line(&meta, stamp)).expect("the meta");
        let mut app = App::new();
        for call in 0..300 {
            app.start_tool("Bash", "make", Some(r#"{"command":"make"}"#));
            app.end_tool(&output(call), true);
            let item: HistoryItem = app.history.pop().expect("the call");
            writeln!(file, "{}", item_line(&item, stamp)).expect("an item");
            let usage = RequestUsage {
                after: call + 1,
                usage: TokenUsage::default(),
                agent: None,
                compact: false,
            };
            writeln!(file, "{}", usage_line(&usage, stamp)).expect("a usage line");
        }
    }
    let size = std::fs::metadata(&path).expect("the file").len() as usize;

    // The one pass first, on a heap nothing has used yet: what a load
    // before it freed, the allocator keeps, and this one would reuse.
    let (rollout, peak) = peak_of(|| {
        let file = std::fs::File::open(&path).expect("the rollout");
        read_rollout(std::io::BufReader::new(file))
            .expect("a readable file")
            .expect("a session")
    });
    // What the load did: the text whole, then four walks over it — the
    // same answers.
    let text = std::fs::read_to_string(&path).expect("the rollout");
    let (meta, items) = parse_session(&text).expect("a session");
    assert_eq!(rollout.meta, meta);
    assert_eq!(rollout.items, items);
    assert_eq!(rollout.checkpoints, parse_checkpoints(&text));
    assert_eq!(rollout.model, parse_model(&text));
    assert_eq!(rollout.usage, parse_usage(&text));
    assert!(!rollout.torn);
    drop((text, items));
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(rollout.items.len(), 300);
    assert_eq!(rollout.usage.len(), 300);
    eprintln!("a {size}-byte rollout: one pass +{peak} bytes");
    // The history itself, and the allocator's slack around it.
    assert!(
        peak < size + size / 2,
        "resuming a {size}-byte rollout raised the peak by {peak} bytes — \
         the load holds the history more than once"
    );
}
