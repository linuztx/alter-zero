//! What a rewind costs in the real binary as the conversation grows (NOT
//! part of the app, NOT run by `cargo test`). The numbers it is read against
//! are in `docs/architecture/scrollback-refill.md`.
//!
//! The probe is the terminal, as `latency_probe` is: it records a
//! conversation of reads, edits, commands and code replies, opens it with
//! `alter-zero --continue` in a pseudo-terminal of its own, and presses Esc
//! Esc Enter. It times the message being back in the composer and the last
//! byte the rewind wrote; after another rewind the preview that Esc Esc opens
//! right behind it; and after that one's the keys typed behind it, of which
//! the slowest to show counts.
//!
//! ```bash
//! cargo build --release && cargo run --release --example rewind_probe
//! cargo run --release --example rewind_probe -- --turns 200 --ssh 1000
//! ```
//!
//! `--ssh KB` puts a line of that many kilobytes a second behind the app, the
//! way ssh does: the app is told it is over ssh, a couple of megabytes are
//! taken in before it is held up, and everything is seen when the line has
//! carried it. `--under CMD` starts the app under a command, one that caps its
//! CPU, say. `--bin PATH` measures another build.

#[cfg(unix)]
use std::io::{BufWriter, Read, Write};
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::mpsc::{Receiver, channel};
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use alter_zero::pty::screen::Screen;
#[cfg(unix)]
use alter_zero::pty::spawn::{PtyProcess, spawn};
#[cfg(unix)]
use serde_json::{Value, json};

/// How long any one wait may take before the probe gives up on the run.
#[cfg(unix)]
const STEP_TIMEOUT: Duration = Duration::from_secs(60);

/// How long nothing has to arrive for a step to be over.
#[cfg(unix)]
const QUIET: Duration = Duration::from_millis(500);

/// The same for a rewind, which is silent for as long as the rows above the
/// screen take to render.
#[cfg(unix)]
const REWOUND: Duration = Duration::from_secs(4);

/// The keys typed behind a rewind, and how far apart: further than the
/// scrollback waits for somebody typing (`tui::refill`), so that each finds
/// some of it on the line ahead of it.
#[cfg(unix)]
const KEYS: &str = "abcdefgh";
#[cfg(unix)]
const KEY_EVERY: Duration = Duration::from_millis(700);

/// What ssh takes in ahead of the line before it holds the writer up:
/// OpenSSH's channel window.
#[cfg(unix)]
const SSH_WINDOW: f64 = 2.0 * 1024.0 * 1024.0;

#[cfg(unix)]
const FRAME_OPEN: &[u8] = b"\x1b[?2026h";

#[cfg(unix)]
struct Options {
    bin: PathBuf,
    turns: Vec<usize>,
    rows: u16,
    cols: u16,
    /// Kilobytes a second the line behind the app carries.
    ssh: Option<f64>,
    under: String,
}

#[cfg(unix)]
fn usage() -> ! {
    eprintln!(
        "usage: rewind_probe [--bin PATH] [--turns N[,N…]] [--rows N] [--cols N] [--ssh KB/S] \
         [--under CMD]"
    );
    std::process::exit(2);
}

#[cfg(unix)]
fn parse_options() -> Options {
    let mut options = Options {
        bin: PathBuf::from("target/release/alter-zero"),
        turns: vec![10, 50, 200],
        rows: 40,
        cols: 120,
        ssh: None,
        under: String::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_else(|| usage());
        let number = || value.parse().unwrap_or_else(|_| usage());
        match flag.as_str() {
            "--bin" => options.bin = PathBuf::from(value),
            "--turns" => {
                options.turns = value
                    .split(',')
                    .map(|turns| turns.parse().unwrap_or_else(|_| usage()))
                    .collect();
            }
            "--rows" => options.rows = number(),
            "--cols" => options.cols = number(),
            "--ssh" => options.ssh = Some(f64::from(number()) * 1000.0),
            "--under" => options.under = value,
            _ => usage(),
        }
    }
    options
}

// ---------------------------------------------------------------------------
// The conversation.
// ---------------------------------------------------------------------------

/// A few lines of Rust, no two of them alike.
#[cfg(unix)]
fn code(function: usize) -> String {
    let scale = 2 + function % 7;
    format!(
        "/// Step {function} of the pipeline, called once per batch.\n\
         pub fn step_{function}(input: &[u8], scale: usize) -> Result<Vec<u8>, String> {{\n    \
             let mut out = Vec::with_capacity(input.len() * scale);\n    \
             for (index, byte) in input.iter().enumerate() {{\n        \
                 if index % {scale} == 0 {{ out.push(byte.wrapping_add({scale} as u8)); }}\n        \
                 else {{ out.extend(std::iter::repeat(*byte).take(scale)); }}\n    \
             }}\n    \
             if out.is_empty() {{ return Err(\"step {function} was empty\".to_string()); }}\n    \
             Ok(out)\n\
         }}\n\n"
    )
}

/// `text` as a file cell numbers it, every `changed`th line a change.
#[cfg(unix)]
fn numbered(text: &str, changed: Option<usize>) -> String {
    let row = |(at, line): (usize, &str)| match changed {
        Some(every) if at % every == every - 1 => {
            format!(
                "{n:>4} -{line}\n{n:>4} +{line} // step {at}\n",
                n = at + 100
            )
        }
        Some(_) => format!("{:>4}  {line}\n", at + 100),
        None => format!("{:>4} {line}\n", at + 1),
    };
    text.lines().enumerate().map(row).collect()
}

/// Record a conversation of `turns` turns, some seventy rows each at 120
/// columns, as the app itself would have.
#[cfg(unix)]
fn record(path: &Path, cwd: &str, turns: usize) -> std::io::Result<()> {
    const STAMP: &str = "2026-12-30T10:00:00.000Z";
    const CLOCK: &str = "10:00 AM";
    let mut out = BufWriter::new(std::fs::File::create(path)?);
    let mut write = |kind: &str, payload: Value| {
        writeln!(
            out,
            "{}",
            json!({"timestamp": STAMP, "type": kind, "payload": payload})
        )
    };
    let said = |role: &str, text: String| json!({"role": role, "text": text, "timestamp": CLOCK});
    let ran = |name: &str, args: &str, output: String| {
        json!({
            "name": name, "args": args, "ok": true, "output": output, "timestamp": CLOCK,
            "shell": false, "truncated": false,
        })
    };
    write(
        "session_meta",
        json!({
            "id": "rewind-probe", "timestamp": STAMP, "cwd": cwd, "model": "dummy_model_name",
            "originator": "alter-zero", "version": "0.1.0",
        }),
    )?;
    let prose = "The **stream** keeps arriving while you type into a `composer` that must answer \
                 at once, whatever the model is doing behind it.";
    for turn in 1..=turns {
        let file: String = (0..10).map(|n| code(turn * 10 + n)).collect();
        let (first, second) = (format!("src/step_{turn}.rs"), format!("src/more_{turn}.rs"));
        let tests: String = (0..40)
            .map(|case| format!("test step_{turn}::case_{case} ... ok\n"))
            .collect();
        write("message", said("user", asked(turn)))?;
        write("message", said("assistant", format!("{prose} {prose}")))?;
        for path in [&first, &second] {
            let read = format!(
                "Read {} lines\n{}",
                file.lines().count(),
                numbered(&file, None)
            );
            write("tool", ran("Read", path, read))?;
        }
        let edited = format!(
            "Updated {first} (+3 -3)\n{}",
            numbered(&(code(turn) + &code(turn + 1)), Some(6))
        );
        write("tool", ran("Edit", &first, edited))?;
        write(
            "tool",
            ran("Bash", "cargo test --lib", format!("Exit code: 0\n{tests}")),
        )?;
        let reply = format!(
            "{prose}\n\n```rust\n{}{}```\n\n{prose}\n\n- {prose}\n- {prose}\n",
            code(turn),
            code(turn + 1)
        );
        write("message", said("assistant", reply))?;
        write(
            "summary",
            json!({"verb": "Hatched", "secs": 42, "timestamp": CLOCK, "tokens": 4200}),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The terminal.
// ---------------------------------------------------------------------------

#[cfg(unix)]
struct Terminal {
    process: PtyProcess,
    /// What the app wrote, each chunk with the instant it was seen.
    output: Receiver<(Instant, Vec<u8>)>,
    screen: Screen,
    /// When the last chunk was seen, and how much there was in all.
    last: Instant,
    bytes: usize,
    frames: usize,
}

#[cfg(unix)]
impl Terminal {
    fn start(command: &str, options: &Options) -> Self {
        let process = spawn(None, command).expect("start the app in a terminal");
        let mut reader = process.master.try_clone().expect("clone the terminal");
        let (tx, output) = channel();
        let line = options.ssh;
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 16 * 1024];
            let mut carried = Instant::now();
            while let Ok(read @ 1..) = reader.read(&mut buf) {
                let mut at = Instant::now();
                if let Some(line) = line {
                    // One byte after another: what is written now is seen
                    // behind everything still on its way.
                    carried = carried.max(at) + Duration::from_secs_f64(read as f64 / line);
                    let ahead = Duration::from_secs_f64(SSH_WINDOW / line);
                    std::thread::sleep((carried - at).saturating_sub(ahead));
                    at = carried;
                }
                if tx.send((at, buf[..read].to_vec())).is_err() {
                    break;
                }
            }
        });
        Self {
            process,
            output,
            screen: Screen::new(options.rows, options.cols),
            last: Instant::now(),
            bytes: 0,
            frames: 0,
        }
    }

    fn send(&mut self, keys: &str) -> Instant {
        let at = Instant::now();
        self.process
            .master
            .write_all(keys.as_bytes())
            .expect("type into the terminal");
        at
    }

    /// Show the next of what arrives within `patience`, and when that was.
    fn show(&mut self, patience: Duration) -> Option<Instant> {
        let (at, chunk) = self.output.recv_timeout(patience).ok()?;
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        self.last = at;
        self.bytes += chunk.len();
        self.frames += chunk
            .windows(FRAME_OPEN.len())
            .filter(|window| *window == FRAME_OPEN)
            .count();
        let replies = self.screen.feed(&chunk);
        self.process
            .master
            .write_all(&replies)
            .expect("answer the app's questions");
        Some(at)
    }

    /// Show what arrives until `done` holds, and when that was — `None` once
    /// nothing has arrived for `quiet`.
    fn until(&mut self, quiet: Duration, done: impl Fn(&Screen) -> bool) -> Option<Instant> {
        loop {
            let at = self.show(quiet)?;
            if done(&self.screen) {
                return Some(at);
            }
        }
    }

    /// Wait for `done`, or give up on the run.
    fn wait(&mut self, what: &str, done: impl Fn(&Screen) -> bool) -> Instant {
        self.until(STEP_TIMEOUT, done).unwrap_or_else(|| {
            eprintln!(
                "{what} never showed:\n{}",
                self.screen.snapshot().rows.join("\n")
            );
            std::process::exit(1);
        })
    }
}

/// Whether some row of the screen holds `text`.
#[cfg(unix)]
fn shows(screen: &Screen, text: &str) -> bool {
    screen.snapshot().rows.iter().any(|row| row.contains(text))
}

/// Whether the composer holds `text`, the cursor behind it.
#[cfg(unix)]
fn holds(screen: &Screen, text: &str) -> bool {
    !screen.cursor_hidden() && screen.holds_at_cursor(text)
}

/// What turn `turn` of the conversation asked.
#[cfg(unix)]
fn asked(turn: usize) -> String {
    format!("turn {turn}")
}

#[cfg(unix)]
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Open a conversation of `turns` turns.
#[cfg(unix)]
fn launch(options: &Options, root: &Path, turns: usize) -> Terminal {
    let dir = |name: &str| root.join(name).display().to_string();
    for name in ["cfg", "skills", "agents", "home", "work", "tmp"] {
        std::fs::create_dir_all(root.join(name)).expect("create the run's directories");
    }
    let day = root.join("sessions/2026/12/30");
    std::fs::create_dir_all(&day).expect("create the run's directories");
    let rollout = day.join("rollout-2026-12-30T10-00-00-0badcafe.jsonl");
    record(&rollout, &dir("work"), turns).expect("record the conversation");
    let bin = std::fs::canonicalize(&options.bin).unwrap_or_else(|err| {
        eprintln!(
            "{}: {err} (run: cargo build --release)",
            options.bin.display()
        );
        std::process::exit(2);
    });
    let mut env = vec![
        ("PATH", std::env::var("PATH").unwrap_or_default()),
        ("TERM", "xterm-256color".into()),
        ("COLORTERM", "truecolor".into()),
        ("LANG", "C.UTF-8".into()),
        ("HOME", dir("home")),
        ("TMPDIR", dir("tmp")),
        ("ALTER_ZERO_CONFIG_DIR", dir("cfg")),
        ("ALTER_ZERO_SESSIONS_DIR", dir("sessions")),
        ("ALTER_ZERO_SKILLS_DIR", dir("skills")),
        ("ALTER_ZERO_AGENTS_DIR", dir("agents")),
        ("ALTER_ZERO_HISTORY_FILE", "/dev/null".into()),
        ("ALTER_ZERO_PROJECT_CONFIG", "0".into()),
        ("ALTER_ZERO_TELEMETRY", "0".into()),
        ("ALTER_ZERO_UPDATE_CHECK", "0".into()),
        ("ALTER_ZERO_CHECKPOINTS", "0".into()),
        ("ALTER_ZERO_PROJECT_DOC_MAX_BYTES", "0".into()),
    ];
    if options.ssh.is_some() {
        env.push(("SSH_TTY", "/dev/pts/0".into()));
    }
    let env: Vec<String> = env
        .iter()
        .map(|(name, value)| format!("{name}={}", quote(value)))
        .collect();
    let command = format!(
        "stty rows {} cols {}; cd {} && exec {} env -i {} {} --continue",
        options.rows,
        options.cols,
        quote(&dir("work")),
        options.under,
        env.join(" "),
        quote(&bin.display().to_string()),
    );
    let mut terminal = Terminal::start(&command, options);
    terminal.wait("the composer", |screen| shows(screen, "dummy_model_name"));
    // The first preview opens on the transcript, which a worker renders
    // behind the first frame. Nothing on the screen says when it has.
    let _ = terminal.until(QUIET, |_| false);
    std::thread::sleep(Duration::from_secs(3));
    terminal
}

/// Esc Esc: how long the preview took to open.
#[cfg(unix)]
fn preview(terminal: &mut Terminal) -> Duration {
    terminal.send("\x1b");
    terminal.wait("the armed Esc", |screen| shows(screen, "esc again to edit"));
    let sent = terminal.send("\x1b");
    let shown = terminal.wait("the preview", |screen| shows(screen, "enter to edit"));
    shown.saturating_duration_since(sent)
}

/// Enter on the preview, which is on turn `turn`: when it was pressed, and
/// when the message was back in the composer.
#[cfg(unix)]
fn rewind(terminal: &mut Terminal, turn: usize) -> (Instant, Instant) {
    let recalled = asked(turn);
    let sent = terminal.send("\r");
    let back = terminal.wait("the recalled message", |screen| holds(screen, &recalled));
    (sent, back)
}

/// Clear the composer of the message turn `turn` put back, which Esc Esc
/// needs.
#[cfg(unix)]
fn clear(terminal: &mut Terminal, turn: usize) {
    let recalled = asked(turn);
    terminal.send("\x15");
    terminal.wait("the empty composer", |screen| {
        !screen.cursor_hidden() && !holds(screen, &recalled)
    });
}

/// Type [`KEYS`] behind `recalled`, the message the rewind of `from` puts
/// back, without waiting for it: how long the slowest took to show.
#[cfg(unix)]
fn type_behind(terminal: &mut Terminal, from: Instant, recalled: &str) -> Duration {
    let mut typed: Vec<Instant> = Vec::new();
    let mut shown = 0;
    let mut slowest = Duration::ZERO;
    while shown < KEYS.len() {
        let due = from + KEY_EVERY * u32::try_from(typed.len() + 1).expect("a few keys");
        if typed.len() < KEYS.len() && Instant::now() >= due {
            typed.push(terminal.send(&KEYS[typed.len()..=typed.len()]));
            continue;
        }
        let patience = if typed.len() < KEYS.len() {
            due.saturating_duration_since(Instant::now())
        } else {
            STEP_TIMEOUT
        };
        let Some(at) = terminal.show(patience) else {
            assert!(typed.len() < KEYS.len(), "a key never showed");
            continue;
        };
        for count in shown + 1..=typed.len() {
            if holds(&terminal.screen, &format!("{recalled}{}", &KEYS[..count])) {
                slowest = slowest.max(at.saturating_duration_since(typed[shown]));
                shown = count;
            }
        }
    }
    slowest
}

#[cfg(unix)]
fn run(options: &Options, turns: usize) {
    let root = std::env::temp_dir().join(format!("rewind-probe-{}-{turns}", std::process::id()));
    let mut terminal = launch(options, &root, turns);
    let ms = |span: Duration| span.as_secs_f64() * 1e3;

    preview(&mut terminal);
    let _ = terminal.until(QUIET, |_| false);
    (terminal.bytes, terminal.frames) = (0, 0);
    let (sent, back) = rewind(&mut terminal, turns);
    let _ = terminal.until(REWOUND, |_| false);
    let (bytes, frames, last) = (terminal.bytes, terminal.frames, terminal.last);

    clear(&mut terminal, turns);
    preview(&mut terminal);
    rewind(&mut terminal, turns - 1);
    clear(&mut terminal, turns - 1);
    let again = preview(&mut terminal);
    let from = terminal.send("\r");
    let key = type_behind(&mut terminal, from, &asked(turns - 2));
    println!(
        "{turns:>6} {:>10.0} {:>10.0} {:>10.0} {:>10.0} {:>8} {frames:>7}",
        ms(back.saturating_duration_since(sent)),
        ms(key),
        ms(last.saturating_duration_since(sent)),
        ms(again),
        bytes / 1000,
    );
    terminal.process.child.kill().expect("stop the app");
    let _ = terminal.process.child.wait();
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
fn main() {
    let options = parse_options();
    println!(
        "rewind_probe: {} · {}x{} · {}",
        options.bin.display(),
        options.cols,
        options.rows,
        options.ssh.map_or_else(
            || "this machine's terminal".to_string(),
            |line| format!("over ssh at {} KB/s", line / 1000.0)
        ),
    );
    println!(
        "{:>6} {:>10} {:>10} {:>10} {:>10} {:>8} {:>7}",
        "turns", "screen ms", "key ms", "last ms", "again ms", "KB", "frames"
    );
    for &turns in &options.turns {
        run(&options, turns);
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("rewind_probe requires a Unix pseudo-terminal");
    std::process::exit(1);
}
