//! Time to first frame of the real binary (NOT part of the app, NOT run by
//! `cargo test`). The numbers it is read against are in
//! `docs/performance/startup.md`.
//!
//! The probe is the terminal: it starts `alter-zero` in a pseudo-terminal of
//! its own, answers its startup questions through the session emulator
//! (`pty::screen::Screen`), and times each launch from the spawn to three
//! moments:
//!
//! - **query** — the terminal is asked where its cursor is: the process is
//!   up, its arguments read and its runtime started (`InlineViewport::init`);
//! - **frame** — the first frame that shows the banner;
//! - **ready** — the first frame whose footer names the model, the composer
//!   under it taking keys;
//! - **recall** — in the `history` scenario, the first ↑, sent the moment
//!   the composer is up, answered with the newest entry.
//!
//! It then quits with Ctrl+C and launches again. Each scenario is a config
//! home of its own, which `--warmup` untimed launches bring to the state a
//! returning user's is in (the built-in skills written, the checkpoint store
//! made) before `--runs` timed ones.
//!
//! Give `--bin` more than once to compare builds: each gets config homes of
//! its own, and their launches alternate, one of each in turn, so every build
//! meets the same noise.
//!
//! ```bash
//! cargo build --release && cargo run --release --example startup_probe
//! cargo run --release --example startup_probe -- --scenario all --runs 50
//! cargo run --release --example startup_probe -- \
//!     --bin /path/to/old/alter-zero --bin target/release/alter-zero
//! ```
//!
//! The scenarios: `demo` (no provider, the offline demo), `configured` (a
//! stub provider on the loopback with a key and a model, added in the user's
//! own `providers.toml` beside the built-ins, in a git checkout with an
//! `AGENTS.md`), `history` (that, with 10,000 entries of input
//! history), `checkpoints` (that, with checkpoints on, so the session-start
//! snapshot runs) and `floor`: the probe's own cost, the same spawn running
//! `true` to its exit, to read the others net of.

#[cfg(unix)]
fn main() {
    probe::main();
}

#[cfg(not(unix))]
fn main() {
    eprintln!("startup_probe requires a Unix pseudo-terminal");
    std::process::exit(1);
}

#[cfg(unix)]
mod probe {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::time::{Duration, Instant};

    use alter_zero::pty::screen::{COLUMNS, ROWS, Screen};
    use alter_zero::pty::spawn::{PtyProcess, spawn};

    /// The model the stub provider lists, and what "ready" is read off.
    const MODEL: &str = "stub-model";

    /// How long one launch may take before the probe gives up on it.
    const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);

    /// How long a quit may take before the probe kills the process.
    const QUIT_TIMEOUT: Duration = Duration::from_secs(5);

    /// Entries in the `history` scenario's input history: the app's cap.
    const HISTORY_ENTRIES: usize = 10_000;

    /// The `history` scenario's newest entry, what its first ↑ brings back.
    const NEWEST_ENTRY: &str = "the entry the probe recalls with the up arrow";

    const SCENARIOS: [&str; 5] = ["floor", "demo", "configured", "history", "checkpoints"];

    struct Options {
        /// The builds to launch; more than one are compared, launch by launch.
        bins: Vec<PathBuf>,
        scenarios: Vec<String>,
        runs: usize,
        warmup: usize,
        json: Option<PathBuf>,
        keep: bool,
        env: Vec<(String, String)>,
    }

    fn usage() -> ! {
        eprintln!(
            "usage: startup_probe [--bin PATH]… [--scenario NAME[,NAME…]|all] [--runs N] \
             [--warmup N] [--env K=V] [--json PATH] [--keep]\n\
             scenarios: {}",
            SCENARIOS.join(" ")
        );
        std::process::exit(2);
    }

    fn parse_options() -> Options {
        let mut options = Options {
            bins: Vec::new(),
            scenarios: ["floor", "demo", "configured"]
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            runs: 20,
            warmup: 2,
            json: None,
            keep: false,
            env: Vec::new(),
        };
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            let mut value = || args.next().unwrap_or_else(|| usage());
            match flag.as_str() {
                "--bin" => options.bins.push(PathBuf::from(value())),
                "--scenario" => {
                    let names = value();
                    options.scenarios = if names == "all" {
                        SCENARIOS.iter().map(|name| (*name).to_string()).collect()
                    } else {
                        names.split(',').map(str::to_string).collect()
                    };
                    if let Some(unknown) = options
                        .scenarios
                        .iter()
                        .find(|name| !SCENARIOS.contains(&name.as_str()))
                    {
                        eprintln!("startup_probe: no scenario {unknown:?}");
                        usage();
                    }
                }
                "--runs" => options.runs = value().parse().unwrap_or_else(|_| usage()),
                "--warmup" => options.warmup = value().parse().unwrap_or_else(|_| usage()),
                "--json" => options.json = Some(PathBuf::from(value())),
                "--keep" => options.keep = true,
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
        if options.bins.is_empty() {
            options
                .bins
                .push(PathBuf::from("target/release/alter-zero"));
        }
        options
    }

    // -----------------------------------------------------------------------
    // The stub provider: a model listing, and a one-word reply to anything else.
    // -----------------------------------------------------------------------

    fn serve(mut stream: TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().expect("clone the socket"));
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
            return;
        }
        let mut length = 0usize;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        if request_line.starts_with("GET") {
            let listing = format!(
                r#"{{"object":"list","data":[{{"id":"{MODEL}","context_length":1000000}}]}}"#
            );
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{listing}",
                listing.len()
            );
            return;
        }
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n\
              data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n\
              data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
              data: [DONE]\n\n",
        );
    }

    fn start_stub() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the stub provider");
        let port = listener.local_addr().expect("the stub's address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || serve(stream));
            }
        });
        port
    }

    // -----------------------------------------------------------------------
    // The scenarios.
    // -----------------------------------------------------------------------

    /// One scenario's launch: where it runs, with what, and what shows it ready.
    struct Launch {
        work: PathBuf,
        env: Vec<(String, String)>,
        /// What the footer shows once the composer is up; `None` for `floor`.
        ready: Option<String>,
        /// What the first ↑ brings back, when the scenario times it.
        recall: Option<&'static str>,
    }

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create a fixture directory");
        }
        std::fs::write(path, contents).expect("write a fixture file");
    }

    /// A small project: a git checkout with an `AGENTS.md` and a few dozen
    /// source files — what the session-start snapshot has to hash.
    fn make_project(work: &Path) {
        write(
            &work.join("AGENTS.md"),
            &"Run the tests before you commit. Keep functions small.\n".repeat(60),
        );
        write(
            &work.join("README.md"),
            "# probe\n\nA project to start in.\n",
        );
        for index in 0..40 {
            write(
                &work.join(format!("src/module_{index}.rs")),
                &format!("pub fn value_{index}() -> u32 {{\n    {index}\n}}\n").repeat(20),
            );
        }
        let _ = std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(work)
            .status();
    }

    /// The input history a long-time user has: the app's cap of entries.
    fn make_history(path: &Path) {
        const WORDS: [&str; 12] = [
            "fix", "the", "failing", "test", "in", "module", "refactor", "parser", "why", "does",
            "cargo", "build",
        ];
        let mut body = String::new();
        let mut seed = 0x2545_f491_u64;
        for index in 0..HISTORY_ENTRIES {
            let mut text = String::new();
            for _ in 0..12 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(WORDS[(seed % WORDS.len() as u64) as usize]);
            }
            // The newest is the one the scenario recalls.
            if index + 1 == HISTORY_ENTRIES {
                text = NEWEST_ENTRY.to_string();
            }
            body.push_str(&alter_zero::history::history_line(
                "startup-probe",
                1_790_000_000 + index as u64,
                &text,
            ));
            body.push('\n');
        }
        write(path, &body);
    }

    fn prepare(scenario: &str, root: &Path, port: u16, extra: &[(String, String)]) -> Launch {
        let dir = |name: &str| root.join(name);
        for name in ["cfg", "sessions", "home", "work", "tmp"] {
            std::fs::create_dir_all(dir(name)).expect("create the run's directories");
        }
        let show = |path: PathBuf| path.display().to_string();
        let mut env: Vec<(String, String)> = vec![
            ("PATH".into(), std::env::var("PATH").unwrap_or_default()),
            ("TERM".into(), "xterm-256color".into()),
            ("LANG".into(), "C.UTF-8".into()),
            ("HOME".into(), show(dir("home"))),
            ("TMPDIR".into(), show(dir("tmp"))),
            ("ALTER_ZERO_CONFIG_DIR".into(), show(dir("cfg"))),
            ("ALTER_ZERO_SESSIONS_DIR".into(), show(dir("sessions"))),
            // No `ALTER_ZERO_SKILLS_DIR` or `ALTER_ZERO_AGENTS_DIR`: either
            // would stand in for the config home's own directories, and a
            // launch syncs the built-ins only into those.
            // What would leave the machine, and what changes from launch to
            // launch, stays off: the day's ping and update check, the tips,
            // the mascot's moves.
            ("ALTER_ZERO_TELEMETRY".into(), "0".into()),
            ("ALTER_ZERO_ANNOUNCEMENTS".into(), "0".into()),
            ("ALTER_ZERO_UPDATE_CHECK".into(), "0".into()),
            ("ALTER_ZERO_TIPS".into(), "0".into()),
            ("ALTER_ZERO_MASCOT_ANIMATION".into(), "0".into()),
        ];
        let mut ready = Some(MODEL.to_string());
        let history = dir("cfg").join("history.jsonl");
        match scenario {
            "floor" => ready = None,
            "demo" => ready = Some(alter_zero::APP_NAME.to_string()),
            _ => {
                make_project(&dir("work"));
                // The user's own layer over the built-ins, as a real launch
                // reads it, not `ALTER_ZERO_PROVIDERS_FILE`'s table alone.
                write(
                    &dir("cfg").join("providers.toml"),
                    &format!(
                        "[providers.stub]\nname = \"Stub\"\n\n[providers.stub.kwargs]\napi_base = \"http://127.0.0.1:{port}/v1\"\n"
                    ),
                );
                env.extend([
                    ("ALTER_ZERO_PROVIDER".into(), "stub".into()),
                    ("ALTER_ZERO_MODEL".into(), MODEL.into()),
                    ("STUB_API_KEY".into(), "stand-in".into()),
                ]);
            }
        }
        if scenario == "history" {
            make_history(&history);
        }
        env.push(("ALTER_ZERO_HISTORY_FILE".into(), show(history)));
        let checkpoints = if scenario == "checkpoints" { "1" } else { "0" };
        env.push(("ALTER_ZERO_CHECKPOINTS".into(), checkpoints.into()));
        env.extend(extra.iter().cloned());
        Launch {
            work: dir("work"),
            env,
            ready,
            recall: (scenario == "history").then_some(NEWEST_ENTRY),
        }
    }

    // -----------------------------------------------------------------------
    // One launch.
    // -----------------------------------------------------------------------

    /// When each moment came, from the spawn.
    #[derive(Default, Clone, Copy)]
    struct Times {
        query: Option<Duration>,
        frame: Option<Duration>,
        ready: Option<Duration>,
        recall: Option<Duration>,
    }

    fn shell_quote(text: &str) -> String {
        format!("'{}'", text.replace('\'', "'\\''"))
    }

    fn command_line(program: &str, launch: &Launch) -> String {
        let assignments: Vec<String> = launch
            .env
            .iter()
            .map(|(key, value)| format!("{key}={}", shell_quote(value)))
            .collect();
        format!(
            "cd {} && exec env -i {} {}",
            shell_quote(&launch.work.display().to_string()),
            assignments.join(" "),
            program,
        )
    }

    /// The terminal's output, one timestamped chunk at a time.
    fn reader(process: &PtyProcess) -> Receiver<(Instant, Vec<u8>)> {
        let mut master = process.master.try_clone().expect("clone the terminal");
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

    fn shows(screen: &Screen, needle: &str) -> bool {
        screen
            .snapshot()
            .rows
            .iter()
            .any(|row| row.contains(needle))
    }

    /// Quit the way a person does, and wait for the process to go: Ctrl+C
    /// again every 100 ms, since a recalled draft takes one of its own.
    fn quit(process: &mut PtyProcess, output: &Receiver<(Instant, Vec<u8>)>) {
        let deadline = Instant::now() + QUIT_TIMEOUT;
        let mut next_press = Instant::now();
        while Instant::now() < deadline {
            if Instant::now() >= next_press {
                let _ = process.master.write_all(b"\x03");
                next_press += Duration::from_millis(100);
            }
            if let Ok(Some(_)) = process.child.try_wait() {
                return;
            }
            let _ = output.recv_timeout(Duration::from_millis(5));
        }
        let _ = process.child.kill();
        let _ = process.child.wait();
    }

    /// The spawn's own cost: the same shell and `env` running `true`.
    fn floor_once(launch: &Launch) -> Result<Times, String> {
        let started = Instant::now();
        let mut process = spawn(None, &command_line("true", launch))
            .map_err(|err| format!("start a terminal: {err}"))?;
        let output = reader(&process);
        process
            .child
            .wait()
            .map_err(|err| format!("wait for true: {err}"))?;
        let elapsed = started.elapsed();
        drop(output);
        Ok(Times {
            query: None,
            frame: Some(elapsed),
            ready: Some(elapsed),
            recall: None,
        })
    }

    fn launch_once(bin: &Path, launch: &Launch) -> Result<Times, String> {
        let Some(ready) = launch.ready.as_deref() else {
            return floor_once(launch);
        };
        let program = shell_quote(&bin.display().to_string());
        let started = Instant::now();
        let mut process = spawn(None, &command_line(&program, launch))
            .map_err(|err| format!("start a terminal: {err}"))?;
        let output = reader(&process);
        let mut input = process.master.try_clone().expect("clone the terminal");
        let mut screen = Screen::new(ROWS, COLUMNS);
        let mut times = Times::default();
        let deadline = started + LAUNCH_TIMEOUT;
        let outcome = loop {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break Err("timed out".to_string());
            };
            let (at, chunk) = match output.recv_timeout(left) {
                Ok(next) => next,
                Err(RecvTimeoutError::Timeout) => break Err("timed out".to_string()),
                Err(RecvTimeoutError::Disconnected) => {
                    break Err("the app exited before it was ready".to_string());
                }
            };
            // Answer first: the app waits on these, so any time the probe
            // spends before it would be counted as the app's.
            let replies = screen.feed(&chunk);
            if !replies.is_empty() {
                let _ = input.write_all(&replies);
                times.query.get_or_insert(at - started);
            }
            if times.frame.is_none() && shows(&screen, alter_zero::APP_NAME) {
                times.frame = Some(at - started);
            }
            if times.ready.is_none() && times.frame.is_some() && shows(&screen, ready) {
                times.ready = Some(at - started);
                let Some(_) = launch.recall else {
                    break Ok(times);
                };
                // ↑ at once, the way a key typed ahead of the frame arrives.
                let _ = input.write_all(b"\x1b[A");
            }
            if times.ready.is_some()
                && let Some(recall) = launch.recall
                && shows(&screen, recall)
            {
                times.recall = Some(at - started);
                break Ok(times);
            }
        };
        if let Err(reason) = &outcome {
            eprintln!(
                "startup_probe: {reason}; the screen:\n{}",
                screen.snapshot().rows.join("\n")
            );
        }
        quit(&mut process, &output);
        outcome
    }

    // -----------------------------------------------------------------------
    // The report.
    // -----------------------------------------------------------------------

    fn ms(duration: Duration) -> f64 {
        duration.as_secs_f64() * 1000.0
    }

    /// The value at `pct` of `sorted`, nearest rank.
    fn percentile(sorted: &[f64], pct: f64) -> f64 {
        if sorted.is_empty() {
            return f64::NAN;
        }
        let rank = ((pct / 100.0) * sorted.len() as f64).ceil() as usize;
        sorted[rank.clamp(1, sorted.len()) - 1]
    }

    fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
        let mut values: Vec<f64> = values.collect();
        values.sort_by(f64::total_cmp);
        values
    }

    fn cell(value: f64) -> String {
        if value.is_nan() {
            "-".to_string()
        } else {
            format!("{value:.2}")
        }
    }

    /// What each build is called in the table: its file name, or its place
    /// in the command line when two share one.
    fn labels(bins: &[PathBuf]) -> Vec<String> {
        let names: Vec<String> = bins
            .iter()
            .map(|bin| {
                bin.file_name().map_or_else(
                    || bin.display().to_string(),
                    |name| name.to_string_lossy().into(),
                )
            })
            .collect();
        let unique = names
            .iter()
            .enumerate()
            .all(|(index, name)| !names[..index].contains(name));
        if unique {
            names
        } else {
            (1..=bins.len()).map(|place| format!("#{place}")).collect()
        }
    }

    pub(super) fn main() {
        let options = parse_options();
        let bins: Vec<PathBuf> = options
            .bins
            .iter()
            .map(|bin| {
                std::fs::canonicalize(bin).unwrap_or_else(|err| {
                    eprintln!("{}: {err} (run: cargo build --release)", bin.display());
                    std::process::exit(2);
                })
            })
            .collect();
        let labels = labels(&bins);
        let port = start_stub();
        println!(
            "startup_probe: {COLUMNS}x{ROWS} · {} runs after {} warmup launches{}",
            options.runs,
            options.warmup,
            if bins.len() > 1 {
                ", the builds' launches alternating"
            } else {
                ""
            }
        );
        for (label, bin) in labels.iter().zip(&bins) {
            println!("  {label}: {}", bin.display());
        }
        let width = labels.iter().map(String::len).max().unwrap_or(0).max(5);
        println!(
            "{:<12} {:<width$} {:>5} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}",
            "scenario",
            "build",
            "runs",
            "query_ms",
            "frame_ms",
            "p90_ms",
            "min_ms",
            "ready_ms",
            "inproc_ms",
            "recall_ms"
        );
        let mut report: Vec<BTreeMap<String, serde_json::Value>> = Vec::new();
        for scenario in &options.scenarios {
            // `floor` launches no build, so one round of it serves them all.
            let builds = if scenario == "floor" { 1 } else { bins.len() };
            let roots: Vec<tempfile::TempDir> = (0..builds)
                .map(|_| {
                    tempfile::Builder::new()
                        .prefix("startup-probe-")
                        .tempdir()
                        .expect("make the run's directory")
                })
                .collect();
            let launches: Vec<Launch> = roots
                .iter()
                .map(|root| prepare(scenario, root.path(), port, &options.env))
                .collect();
            // One launch of each build in turn, the first of them moving on
            // a place each round, so a slow spell lands on every build alike.
            let mut runs: Vec<Vec<Times>> = vec![Vec::with_capacity(options.runs); builds];
            for round in 0..options.warmup + options.runs {
                for turn in 0..builds {
                    let build = (round + turn) % builds;
                    let Ok(times) = launch_once(&bins[build], &launches[build]) else {
                        std::process::exit(1);
                    };
                    if round >= options.warmup {
                        runs[build].push(times);
                    }
                }
            }
            for (build, runs) in runs.iter().enumerate() {
                let label = if scenario == "floor" {
                    "-"
                } else {
                    &labels[build]
                };
                let query = sorted(runs.iter().filter_map(|t| t.query).map(ms));
                let frame = sorted(runs.iter().filter_map(|t| t.frame).map(ms));
                let ready = sorted(runs.iter().filter_map(|t| t.ready).map(ms));
                let inproc = sorted(runs.iter().filter_map(|t| Some(ms(t.frame? - t.query?))));
                let recall = sorted(runs.iter().filter_map(|t| t.recall).map(ms));
                println!(
                    "{:<12} {:<width$} {:>5} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}",
                    scenario,
                    label,
                    runs.len(),
                    cell(percentile(&query, 50.0)),
                    cell(percentile(&frame, 50.0)),
                    cell(percentile(&frame, 90.0)),
                    cell(frame.first().copied().unwrap_or(f64::NAN)),
                    cell(percentile(&ready, 50.0)),
                    cell(percentile(&inproc, 50.0)),
                    cell(percentile(&recall, 50.0)),
                );
                // Each launch's moments together, in the order they ran, so
                // the runs of several probes can be pooled and paired again.
                let launches: Vec<serde_json::Value> = runs
                    .iter()
                    .map(|times| {
                        serde_json::json!({
                            "query_ms": times.query.map(ms),
                            "frame_ms": times.frame.map(ms),
                            "ready_ms": times.ready.map(ms),
                            "recall_ms": times.recall.map(ms),
                        })
                    })
                    .collect();
                let mut entry = BTreeMap::new();
                entry.insert("scenario".to_string(), serde_json::json!(scenario));
                if scenario != "floor" {
                    entry.insert(
                        "bin".to_string(),
                        serde_json::json!(bins[build].display().to_string()),
                    );
                }
                entry.insert("launches".to_string(), serde_json::json!(launches));
                report.push(entry);
            }
            if options.keep {
                for root in roots {
                    println!("  kept {}", root.keep().display());
                }
            }
        }
        if let Some(path) = &options.json {
            let body = serde_json::to_string_pretty(&report).expect("serialize the report");
            std::fs::write(path, body).expect("write the report");
        }
    }
}
