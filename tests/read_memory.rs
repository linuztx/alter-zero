//! A `read` of a few lines of a huge file must cost those lines, not the
//! file (`docs/performance/memory.md`, *A read held the whole file*).
//!
//! The tool read the whole file into memory before it took the window the
//! model asked for — and copied it once more when it was not valid UTF-8 —
//! so fifty lines at the end of a 200 MB log cost 200 MB, and glibc kept the
//! pages. It now streams the file: the lines before the window are counted
//! and passed over, and the window is kept only as far as the output cap.
//!
//! Its own binary because the reading is process-wide
//! (`tests/model_parse_memory.rs`'s pattern); skips where `/proc` is absent.

use std::io::Write;

use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor};
use alter_zero::llm::tools::ToolCallRequest;
use alter_zero::stream::CancelToken;

fn vm_kb(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

fn read(path: &std::path::Path, offset: Option<usize>, limit: usize) -> (String, bool) {
    let mut arguments = serde_json::json!({ "file_path": path, "limit": limit });
    if let Some(offset) = offset {
        arguments["offset"] = offset.into();
    }
    let outcome = RealToolExecutor::new().execute(
        &ToolCallRequest {
            id: "call_read".into(),
            name: "read".into(),
            arguments: arguments.to_string(),
        },
        &CancelToken::new(),
        &mut |_| {},
    );
    (outcome.output, outcome.ok)
}

#[test]
fn reading_the_end_of_a_huge_log_costs_the_window() {
    let Some(_) = vm_kb("VmHWM:") else {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    };
    let dir = std::env::temp_dir().join(format!("alter-zero-read-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let path = dir.join("build.log");
    let lines = 2_000_000;
    {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path).expect("the log"));
        for line in 1..=lines {
            writeln!(
                file,
                "{line:07} compiling crate {} of the workspace",
                line % 977
            )
            .expect("a line");
        }
    }
    let size = std::fs::metadata(&path).expect("the log").len();
    assert!(size > 60 * 1024 * 1024, "a log of {size} bytes");

    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let before = vm_kb("VmRSS:").expect("rss");
    let (tail, ok) = read(&path, Some(lines - 49), 50);
    let (past, _) = read(&path, Some(lines + 7), 50);
    let (head, _) = read(&path, None, 3);
    let peak = vm_kb("VmHWM:").expect("hwm");
    let _ = std::fs::remove_dir_all(&dir);

    assert!(ok, "{tail}");
    assert!(
        tail.starts_with(&format!("{} {:07} compiling", lines - 49, lines - 49)),
        "{tail}"
    );
    assert!(tail.ends_with(&format!(
        "{lines:07} compiling crate {} of the workspace",
        lines % 977
    )));
    assert_eq!(tail.lines().count(), 50);
    assert_eq!(
        past,
        format!(
            "(file has {lines} lines; offset {} is past the end)",
            lines + 7
        )
    );
    assert_eq!(head.lines().count(), 3);

    let growth = peak.saturating_sub(before) * 1024;
    eprintln!("three reads of a {size}-byte log: peak +{growth} bytes");
    assert!(
        growth < 8 * 1024 * 1024,
        "reading 50 lines of a {size}-byte log raised the peak by {growth} bytes — \
         the read holds the whole file"
    );
}
