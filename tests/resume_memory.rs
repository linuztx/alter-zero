//! Loading a recorded conversation must cost about the history it keeps
//! (`docs/performance/memory.md`, `docs/sessions/resume.md`).
//!
//! `/resume`, `--resume` and `--continue` used to read the rollout whole into
//! one string and keep it alive while four readers parsed it: the transcript,
//! the checkpoints, the model selection (walked back from the end, so across
//! the whole file when the only `model` line is line 2), and the usage lines,
//! whose reader built a second complete history only to count the items
//! ahead of each line. On the 16.8 MB rollout below — 3,690 items holding
//! 15.7 MB of text — that peaked **50.7 MB** above where it started, 3.22x
//! the history, and left 33.2 MB resident (2.11x) with the text gone: the
//! second history's small blocks went back to the heap, where glibc keeps
//! them, and freeing the file-sized string raised the process's mmap
//! threshold to that size, so later large blocks are carved from the heap
//! and stay too. The one pass (`session::parse_rollout`) reads a line at a
//! time and builds the history once: **17.2 MB** at the peak and at rest,
//! 1.09x. The gate allows 1.3x.
//!
//! An integration test of its own because the reading is process-wide: a
//! lone `#[test]` has nothing running beside it to pollute it.

use std::io::{BufWriter, Write};
use std::path::Path;

/// A `/proc/self/status` field in KiB — `None` where `/proc` isn't available
/// (the gate then skips rather than asserting on noise).
fn status_kib(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|line| line.strip_prefix(field))?;
    value
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .trim()
        .parse()
        .ok()
}

/// Reset the peak (`VmHWM`) to what is resident now — Linux 4.0's
/// `clear_refs` value 5. `false` where the kernel refuses it.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// The size of the rollout the gate loads: a long working session's worth.
const ROLLOUT_BYTES: usize = 16 * 1024 * 1024;

/// One JSON string literal of `text`, quotes and escapes included.
fn json(text: &str) -> String {
    serde_json::to_string(text).expect("a string serializes")
}

/// `count` numbered lines of source-looking text — what a `read` returns.
fn numbered(count: usize, seed: usize) -> String {
    (1..=count)
        .map(|n| {
            format!("{n:>5} fn step_{seed}_{n}(value: &str) -> usize {{ value.len() * {n} }}\n")
        })
        .collect()
}

/// The rollout being written: its lines go straight to the file, so nothing
/// the size of the file is ever built here, and the bytes of text the
/// history will keep are counted as they go.
struct Rollout {
    out: BufWriter<std::fs::File>,
    written: usize,
    /// Every string a history item ends up holding, in bytes.
    kept: usize,
    /// History items (the usage, model and checkpoint lines are sidecars).
    items: usize,
    turns: usize,
}

const STAMP: &str = r#""timestamp":"2026-11-30T10:00:00.000Z""#;
const SHOWN: &str = "03:20 PM";

impl Rollout {
    fn line(&mut self, text: &str) {
        self.written += text.len() + 1;
        self.out.write_all(text.as_bytes()).expect("write");
        self.out.write_all(b"\n").expect("write");
    }

    fn message(&mut self, role: &str, text: &str) {
        self.line(&format!(
            r#"{{{STAMP},"type":"message","payload":{{"role":"{role}","text":{},"timestamp":"{SHOWN}"}}}}"#,
            json(text)
        ));
        self.kept += text.len() + SHOWN.len();
        self.items += 1;
    }

    fn tool(&mut self, name: &str, args: &str, arguments: &str, output: &str) {
        self.line(&format!(
            r#"{{{STAMP},"type":"tool","payload":{{"name":"{name}","args":{},"ok":true,"exit_code":0,"duration_ms":412,"output":{},"timestamp":"{SHOWN}","shell":false,"truncated":false,"arguments":{}}}}}"#,
            json(args),
            json(output),
            json(arguments),
        ));
        self.kept += name.len() + args.len() + output.len() + SHOWN.len() + arguments.len();
        self.items += 1;
    }

    fn reasoning(&mut self, text: &str) {
        self.line(&format!(
            r#"{{{STAMP},"type":"reasoning","payload":{{"text":{},"timestamp":"{SHOWN}","secs":4,"tokens":480}}}}"#,
            json(text)
        ));
        self.kept += text.len() + SHOWN.len();
        self.items += 1;
    }

    fn summary(&mut self) {
        self.line(&format!(
            r#"{{{STAMP},"type":"summary","payload":{{"verb":"Hatched","secs":12,"timestamp":"{SHOWN}","tokens":93240,"cached":46000,"cache_write":0}}}}"#
        ));
        self.kept += SHOWN.len();
        self.items += 1;
    }

    fn usage(&mut self, input: u64) {
        self.line(&format!(
            r#"{{{STAMP},"type":"usage","payload":{{"input":{input},"output":312,"cached":{},"cache_write":0,"reasoning":64}}}}"#,
            input / 2
        ));
    }

    fn checkpoint(&mut self) {
        let (turn, after) = (self.turns, self.items);
        self.line(&format!(
            r#"{{{STAMP},"type":"checkpoint","payload":{{"commit":"{turn:040x}","after":{after}}}}}"#
        ));
    }

    /// One turn of a working session: a prompt, a thought, a reply, a read,
    /// a command, an edit and a write, and the requests that made them.
    fn turn(&mut self) {
        let turn = self.turns;
        let module = format!("src/module_{turn}.rs");
        let test = format!("src/module_{turn}_test.rs");
        self.message(
            "user",
            &format!("Please look at module {turn} and fix the failing case. ").repeat(5),
        );
        self.usage(18_240);
        self.reasoning(
            &format!("I should read module {turn} first, then run its tests. ").repeat(36),
        );
        self.message(
            "assistant",
            &format!("Reading module {turn} and its tests now. ").repeat(25),
        );
        self.tool(
            "Read",
            &module,
            &format!(r#"{{"file_path":"/home/user/repo/{module}"}}"#),
            &numbered(180, turn),
        );
        self.tool(
            "Bash",
            "cargo test",
            r#"{"command":"cargo test"}"#,
            &format!(
                "Exit code: 0\n{}",
                "test result: ok. 48 passed; 0 failed\n".repeat(80)
            ),
        );
        self.usage(31_000);
        let edit = serde_json::json!({
            "file_path": format!("/home/user/repo/{module}"),
            "old_string": format!("    let total = step_{turn}(value);\n").repeat(20),
            "new_string": format!("    let total = step_{turn}(value).max(1);\n").repeat(20),
        })
        .to_string();
        self.tool(
            "Edit",
            &module,
            &edit,
            &format!("Updated {module} (+20 -20)\n{}", numbered(40, turn + 1)),
        );
        let content = numbered(120, turn + 2);
        let write = serde_json::json!({
            "file_path": format!("/home/user/repo/{test}"),
            "content": content,
        })
        .to_string();
        self.tool(
            "Write",
            &test,
            &write,
            &format!("Wrote 120 lines to {test}\n{content}"),
        );
        self.usage(44_000);
        self.message(
            "assistant",
            &format!("Fixed module {turn}: the case now passes. ").repeat(20),
        );
        self.summary();
        self.checkpoint();
        self.turns += 1;
    }
}

/// Write a rollout of about `bytes` to `path`, shaped like a long working
/// session with its one `model` line on line 2 (where a backward walk for it
/// has the whole file to cross). Returns the writer, whose tally is the
/// bytes of text the history keeps, its items and its turns.
fn write_rollout(path: &Path, bytes: usize) -> Rollout {
    let file = std::fs::File::create(path).expect("create the rollout");
    let mut rollout = Rollout {
        out: BufWriter::new(file),
        written: 0,
        kept: 0,
        items: 0,
        turns: 0,
    };
    rollout.line(
        r#"{"timestamp":"2026-11-30T10:00:00.000Z","type":"session_meta","payload":{"id":"gate","timestamp":"2026-11-30T10:00:00.000Z","cwd":"/home/user/repo","model":"vendor/model-1","originator":"alter-zero","version":"0.20.0"}}"#,
    );
    rollout.line(
        r#"{"timestamp":"2026-11-30T10:00:00.000Z","type":"model","payload":{"provider":"openrouter","model":"vendor/model-1","vision":true,"context":200000}}"#,
    );
    while rollout.written < bytes {
        rollout.turn();
    }
    rollout.out.flush().expect("flush");
    rollout
}

#[test]
fn loading_a_rollout_costs_about_the_history_it_keeps() {
    if status_kib("VmRSS").is_none() {
        eprintln!("no /proc — skipping the resident-memory gate");
        return;
    }
    let dir = tempfile::tempdir().expect("a temp dir");

    // Warm the parse path on a small rollout first, so the reading below
    // sees this load's cost rather than one-time first-touch costs.
    let small = dir.path().join("small.jsonl");
    drop(write_rollout(&small, 64 * 1024));
    let file = std::fs::File::open(&small).expect("open");
    drop(alter_zero::session::parse_rollout(std::io::BufReader::new(file)).expect("reads"));

    let path = dir.path().join("rollout.jsonl");
    let written = write_rollout(&path, ROLLOUT_BYTES);
    let (kept, count, turns) = (written.kept, written.items, written.turns);
    drop(written);
    let file_bytes = std::fs::metadata(&path).expect("stat").len();

    let before = status_kib("VmRSS").expect("rss");
    if !reset_peak() {
        eprintln!("the kernel won't reset VmHWM — skipping the resident-memory gate");
        return;
    }
    // The load `/resume`, `--resume` and `--continue` run.
    let file = std::fs::File::open(&path).expect("open");
    let rollout = alter_zero::session::parse_rollout(std::io::BufReader::new(file))
        .expect("reads")
        .expect("a rollout");
    let peak = status_kib("VmHWM").expect("hwm").saturating_sub(before) * 1024;
    let retained = status_kib("VmRSS").expect("rss").saturating_sub(before) * 1024;

    assert_eq!(rollout.meta.id, "gate");
    assert_eq!(rollout.items.len(), count, "every item loads");
    assert_eq!(rollout.checkpoints.len(), turns);
    assert_eq!(rollout.usage.len(), turns * 3);
    assert!(rollout.model.is_some());
    eprintln!(
        "a {file_bytes}-byte rollout of {count} items holding {kept} bytes of text: peak \
         growth {peak} bytes ({:.2}x the history), {retained} bytes retained ({:.2}x)",
        peak as f64 / kept as f64,
        retained as f64 / kept as f64,
    );
    // The history itself, its items' own fields and a line of the file: the
    // four-pass load this replaced peaked at 3.22x.
    assert!(
        peak <= kept * 13 / 10,
        "loading a {file_bytes}-byte rollout raised the peak by {peak} bytes for {kept} bytes \
         of history — the file is being held whole or parsed more than once"
    );
}
