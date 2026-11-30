//! Loading the input history must hold it once, not three times
//! (`docs/memory.md`, *The input history, held three times to load once*).
//!
//! Every launch seeds ↑/↓ recall and Ctrl+R from `history.jsonl`: up to ten
//! thousand entries, a pasted log among them kept whole up to 100 KiB. The
//! load read the file whole, parsed every entry into a list, and the seed
//! copied each one again into the recall buffer — the history three times
//! over before the first frame, on the main thread, whose arena keeps its
//! high-water mark for the whole session. The file is now read a line at a
//! time and each entry is moved into the buffer.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use std::io::Write;

use alter_zero::app::App;
use alter_zero::history::{history_line, parse_history_from};

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

#[test]
fn loading_the_input_history_holds_it_once() {
    let Some(_) = vm_kb("VmHWM:") else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let dir =
        std::env::temp_dir().join(format!("alter-zero-history-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let path = dir.join("history.jsonl");
    let mut text_bytes = 0;
    {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path).expect("the file"));
        for entry in 0..10_000 {
            // Nine prompts in ten are short; every tenth is a pasted log.
            let text = if entry % 10 == 9 {
                format!(
                    "paste {entry}\n{}",
                    "error: build failed at step 42\n".repeat(650)
                )
            } else {
                format!("fix the failing test in module {entry} and run the suite again")
            };
            text_bytes += text.len();
            writeln!(file, "{}", history_line("session", 1_700_000_000, &text)).expect("a line");
        }
    }

    let mut app = App::new();
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let before = vm_kb("VmRSS:").expect("rss");
    let file = std::fs::File::open(&path).expect("the history");
    app.seed_input_history(parse_history_from(std::io::BufReader::new(file)));
    let peak = vm_kb("VmHWM:").expect("hwm");
    let _ = std::fs::remove_dir_all(&dir);

    let growth = peak.saturating_sub(before) * 1024;
    eprintln!("a {text_bytes}-byte history: load peak +{growth} bytes");
    // The entries themselves, and the allocator's slack around them.
    assert!(
        growth < text_bytes + text_bytes / 2,
        "loading a {text_bytes}-byte history raised the peak by {growth} bytes — \
         the load holds the history more than once"
    );
}
