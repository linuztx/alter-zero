//! Time from launch to the first painted frame of the real binary (NOT part of
//! the app, NOT run by `cargo test`). The numbers it is read against are in
//! `docs/performance/startup.md`.
//!
//! The probe is the terminal: it starts `alter-zero` in a pseudo-terminal of
//! its own, answers its startup questions through the session emulator
//! (`pty::screen::Screen`), and times two moments from the spawn: the startup
//! query (the app is up and has put the terminal in raw mode), and the end of
//! the first synchronized update after the answer (the first frame). Every
//! launch runs in the same throwaway home and config home, after warm-up
//! launches that pay the first run's writes, so what is timed is an ordinary
//! relaunch.
//!
//! ```bash
//! cargo build --release && cargo run --release --example startup_probe
//! cargo run --release --example startup_probe -- --offline --runs 41
//! cargo run --release --example startup_probe -- --env ALTER_ZERO_CHECKPOINTS=1
//! ```
//!
//! Each app launch is paired with one of a **stand-in** for the app, just
//! before it — this probe re-run as a program that asks the same question and
//! paints one empty frame — so the shell, `setsid` and `exec` the spawn goes
//! through can be told apart from the app's own time. The report closes on
//! the median of the per-pair differences: a machine that slows down mid-run
//! slows both sides of a pair, where two separate batches would drift apart.
//! By default the app has a provider configured (a stub on a closed loopback
//! port, which nothing on the way to the first frame calls); `--offline`
//! times the offline demo instead. `--cwd DIR` launches in `DIR` rather than
//! a small generated project, and `--env KEY=VALUE` (repeatable) adds to the
//! environment. Telemetry and the update check are off, so nothing leaves
//! the machine.

#[cfg(unix)]
mod probe {
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::time::{Duration, Instant};

    use alter_zero::pty::screen::{COLUMNS, ROWS, Screen};
    use alter_zero::pty::spawn::{PtyProcess, spawn};

    /// The cursor position request the app's startup query ends on.
    const QUERY: &[u8] = b"\x1b[6n";
    /// The end of a synchronized update: one frame on the screen.
    const FRAME_END: &[u8] = b"\x1b[?2026l";
    /// How long one launch may take before the probe gives up on it.
    const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);

    struct Options {
        bin: PathBuf,
        runs: usize,
        warmup: usize,
        offline: bool,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
    }

    fn usage() -> ! {
        eprintln!(
            "usage: startup_probe [--bin PATH] [--runs N] [--warmup N] [--offline] \
             [--cwd DIR] [--env KEY=VALUE]..."
        );
        std::process::exit(2);
    }

    fn parse_options() -> Options {
        let mut options = Options {
            bin: PathBuf::from("target/release/alter-zero"),
            runs: 31,
            warmup: 2,
            offline: false,
            cwd: None,
            env: Vec::new(),
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            let mut value = || args.next().unwrap_or_else(|| usage());
            match arg.as_str() {
                "--bin" => options.bin = PathBuf::from(value()),
                "--runs" => options.runs = value().parse().unwrap_or_else(|_| usage()),
                "--warmup" => options.warmup = value().parse().unwrap_or_else(|_| usage()),
                "--offline" => options.offline = true,
                "--cwd" => options.cwd = Some(PathBuf::from(value())),
                "--env" => {
                    let pair = value();
                    let (key, val) = pair.split_once('=').unwrap_or_else(|| usage());
                    options.env.push((key.to_string(), val.to_string()));
                }
                _ => usage(),
            }
        }
        if options.runs == 0 {
            usage();
        }
        options
    }

    /// The two moments of one launch, from the spawn.
    #[derive(Clone, Copy)]
    struct Launch {
        query: Duration,
        frame: Duration,
    }

    fn shell_quote(text: &str) -> String {
        format!("'{}'", text.replace('\'', "'\\''"))
    }

    /// Start `program` in a terminal of its own, answer what it asks, and time
    /// the query and the first frame after the answer.
    fn launch(command: &str) -> Launch {
        let start = Instant::now();
        let PtyProcess { mut child, master } = spawn(None, command).unwrap_or_else(|err| {
            eprintln!("could not start a terminal: {err}");
            std::process::exit(1);
        });
        let mut input = master.try_clone().expect("clone the terminal");
        let output = read_in_background(master);
        let mut screen = Screen::new(ROWS, COLUMNS);
        let mut seen: Vec<u8> = Vec::new();
        let mut query = None;
        let mut answered_at = None;
        let frame = loop {
            let left = LAUNCH_TIMEOUT.saturating_sub(start.elapsed());
            let (at, chunk) = match output.recv_timeout(left) {
                Ok(read) => read,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    eprintln!(
                        "no first frame within {LAUNCH_TIMEOUT:?}; the screen:\n{}",
                        screen.snapshot().rows.join("\n")
                    );
                    std::process::exit(1);
                }
            };
            seen.extend_from_slice(&chunk);
            let replies = screen.feed(&chunk);
            if !replies.is_empty() {
                let _ = input.write_all(&replies);
            }
            if query.is_none() && contains(&seen, QUERY) {
                query = Some(at - start);
                answered_at = Some(seen.len());
            }
            if let Some(offset) = answered_at
                && contains(&seen[offset..], FRAME_END)
            {
                break at - start;
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        Launch {
            query: query.unwrap_or_default(),
            frame,
        }
    }

    /// The terminal's output as it arrives, each read stamped when it landed.
    fn read_in_background(mut master: std::fs::File) -> Receiver<(Instant, Vec<u8>)> {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 65_536];
            loop {
                match master.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send((Instant::now(), buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        rx
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    /// The throwaway tree every launch shares: a home, a config home, a
    /// sessions directory, a temp directory and a small project to start in.
    fn prepare(root: &Path, options: &Options) -> Vec<(String, String)> {
        for dir in ["home", "cfg", "sessions", "tmp", "work/src"] {
            std::fs::create_dir_all(root.join(dir)).expect("create the run's directories");
        }
        let project = [
            (
                "work/Cargo.toml",
                "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n",
            ),
            (
                "work/src/main.rs",
                "fn main() {\n    println!(\"hello\");\n}\n",
            ),
            (
                "work/README.md",
                "# probe\n\nA small project to start in.\n",
            ),
        ];
        for (path, contents) in project {
            std::fs::write(root.join(path), contents).expect("write the project");
        }
        let dir = |name: &str| root.join(name).display().to_string();
        let mut env: Vec<(String, String)> = vec![
            ("PATH".into(), std::env::var("PATH").unwrap_or_default()),
            ("LANG".into(), "C.UTF-8".into()),
            ("HOME".into(), dir("home")),
            ("TMPDIR".into(), dir("tmp")),
            ("ALTER_ZERO_CONFIG_DIR".into(), dir("cfg")),
            ("ALTER_ZERO_SESSIONS_DIR".into(), dir("sessions")),
            ("ALTER_ZERO_TELEMETRY".into(), "0".into()),
            ("ALTER_ZERO_UPDATE_CHECK".into(), "0".into()),
        ];
        if !options.offline {
            // A port nothing listens on: a request the app makes on its way
            // to the first frame would fail at once instead of waiting.
            let port = std::net::TcpListener::bind("127.0.0.1:0")
                .and_then(|listener| listener.local_addr())
                .map(|addr| addr.port())
                .expect("find a free loopback port");
            let providers = root.join("providers.toml");
            std::fs::write(
                &providers,
                format!(
                    "[providers.stub]\nname = \"Stub\"\n\n[providers.stub.kwargs]\n\
                     api_base = \"http://127.0.0.1:{port}/v1\"\n"
                ),
            )
            .expect("write the providers file");
            env.extend([
                (
                    "ALTER_ZERO_PROVIDERS_FILE".into(),
                    providers.display().to_string(),
                ),
                ("ALTER_ZERO_PROVIDER".into(), "stub".into()),
                ("ALTER_ZERO_MODEL".into(), "stub-model".into()),
                ("STUB_API_KEY".into(), "stand-in".into()),
            ]);
        }
        env.extend(options.env.iter().cloned());
        env
    }

    fn command(cwd: &Path, env: &[(String, String)], program: &[String]) -> String {
        let assignments: Vec<String> = env
            .iter()
            .map(|(key, value)| format!("{key}={}", shell_quote(value)))
            .collect();
        let program: Vec<String> = program.iter().map(|part| shell_quote(part)).collect();
        format!(
            "cd {} && exec env -i {} {}",
            shell_quote(&cwd.display().to_string()),
            assignments.join(" "),
            program.join(" "),
        )
    }

    fn median(sorted: &[f64]) -> f64 {
        let mid = sorted.len() / 2;
        if sorted.len().is_multiple_of(2) {
            f64::midpoint(sorted[mid - 1], sorted[mid])
        } else {
            sorted[mid]
        }
    }

    /// Median, min and max of one moment, in milliseconds.
    fn summary(launches: &[Launch], moment: impl Fn(&Launch) -> Duration) -> [f64; 3] {
        let mut ms: Vec<f64> = launches
            .iter()
            .map(|launch| moment(launch).as_secs_f64() * 1000.0)
            .collect();
        ms.sort_by(f64::total_cmp);
        [median(&ms), ms[0], ms[ms.len() - 1]]
    }

    fn report(label: &str, launches: &[Launch]) {
        let query = summary(launches, |launch| launch.query);
        let frame = summary(launches, |launch| launch.frame);
        for (moment, [median, min, max]) in [("query", query), ("frame", frame)] {
            println!("  {label:9} {moment}  {median:8.2} {min:8.2} {max:8.2}");
        }
    }

    /// The median of one per-pair difference, in milliseconds: each app
    /// launch against the stand-in launched just before it, so a machine
    /// that slows down mid-run slows both sides of every pair.
    fn paired(pairs: &[(Launch, Launch)], gap: impl Fn(&Launch) -> Duration) -> f64 {
        let mut ms: Vec<f64> = pairs
            .iter()
            .map(|(floor, app)| (gap(app).as_secs_f64() - gap(floor).as_secs_f64()) * 1000.0)
            .collect();
        ms.sort_by(f64::total_cmp);
        median(&ms)
    }

    /// The stand-in's whole life: raw mode, the query, one empty frame once
    /// it is answered, then wait to be killed — the app's first frame with
    /// none of the app.
    pub fn stand_in() {
        use rustix::termios::{OptionalActions, tcgetattr, tcsetattr};
        let stdin = std::io::stdin();
        if let Ok(mut termios) = tcgetattr(&stdin) {
            termios.make_raw();
            let _ = tcsetattr(&stdin, OptionalActions::Now, &termios);
        }
        let mut stdout = std::io::stdout();
        let _ = stdout.write_all(QUERY);
        let _ = stdout.flush();
        let mut byte = [0u8; 1];
        let mut input = stdin.lock();
        while input.read(&mut byte).is_ok_and(|n| n == 1) && byte[0] != b'R' {}
        let _ = stdout.write_all(b"\x1b[?2026h\x1b[?2026l");
        let _ = stdout.flush();
        while input.read(&mut byte).is_ok_and(|n| n == 1) {}
    }

    pub fn main() {
        let options = parse_options();
        let bin = std::fs::canonicalize(&options.bin).unwrap_or_else(|err| {
            eprintln!(
                "{}: {err} (run: cargo build --release)",
                options.bin.display()
            );
            std::process::exit(2);
        });
        let root = std::env::temp_dir().join(format!("startup-probe-{}", std::process::id()));
        let env = prepare(&root, &options);
        let cwd = options.cwd.clone().unwrap_or_else(|| root.join("work"));
        let me = std::env::current_exe().expect("find this probe's own path");
        println!(
            "{} launches each after {} warm-up, {COLUMNS}x{ROWS}, {} — ms from the spawn",
            options.runs,
            options.warmup,
            if options.offline {
                "offline demo"
            } else {
                "provider configured"
            },
        );
        println!("                   median      min      max");
        let stand_in = command(&cwd, &env, &[me.display().to_string(), "--stand-in".into()]);
        let app = command(&cwd, &env, &[bin.display().to_string()]);
        for _ in 0..options.warmup {
            launch(&stand_in);
            launch(&app);
        }
        // Interleaved, so drift lands on both sides of every pair.
        let pairs: Vec<(Launch, Launch)> = (0..options.runs)
            .map(|_| (launch(&stand_in), launch(&app)))
            .collect();
        let (floors, apps): (Vec<Launch>, Vec<Launch>) = pairs.iter().copied().unzip();
        report("stand-in", &floors);
        report("app", &apps);
        println!(
            "the app's own, median over pairs: {:.2} ms to its query, {:.2} ms from the \
             answer to its first frame, {:.2} ms in all",
            paired(&pairs, |launch| launch.query),
            paired(&pairs, |launch| launch.frame - launch.query),
            paired(&pairs, |launch| launch.frame),
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(unix)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--stand-in") {
        probe::stand_in();
    } else {
        probe::main();
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("startup_probe drives a pseudo-terminal, which this platform does not have");
}
