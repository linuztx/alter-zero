//! The anonymous daily usage ping at the boundary (`docs/distribution/telemetry.md`): the
//! install id's mint, the one-time notice, the send, and the record of the
//! delivered day and version — everything `telemetry` (the pure half) leaves
//! to the side that can read a clock, draw entropy, touch the file and spawn
//! a thread.
//!
//! Four rules hold the whole thing to its promise:
//!
//! - **Nothing happens unless telemetry is active.** No config home, an
//!   environment that forbids it (`ALTER_ZERO_TELEMETRY=0`,
//!   `DO_NOT_TRACK=1`), or the user's own saved `false` all resolve to
//!   `telemetry_active() == false` before [`Session::telemetry_tick`] mints
//!   an id, shows a notice or spawns anything. A forbidding environment
//!   additionally makes the `/settings` row *unavailable*
//!   (`config::telemetry_forbidden_by_env`), so it cannot be cycled back on
//!   from inside the app — an opt-out that a keystroke could undo would not
//!   be one.
//! - **No ping before the disclosure.** Every path that can send goes
//!   through [`Session::telemetry_tick`], which commits the notice first
//!   when this install has not been shown the one that names all a ping
//!   carries. Having the two call sites each remember to do that is how the
//!   `/settings` path came to send a ping nobody had been told of.
//! - **After the first frame, never before it.** `Session::bootstrap` calls
//!   [`Session::start_telemetry`] once `paint_first_frame` has queued the
//!   banner, and the send runs on a detached worker
//!   (`workers::spawn_telemetry_ping`), so a slow or dead collector costs
//!   the user nothing.
//! - **The loop writes the file; the worker only reports.** The worker sends
//!   back the day it delivered and the version the ping carried
//!   (`telemetry::Delivery`) and [`Session::on_telemetry_result`] records
//!   both, so `telemetry.json` has one writer thread and the `/settings`
//!   toggle can never race it. Every write is
//!   `config::update_telemetry_file`'s read-modify-write, so a day recorded
//!   while the user was turning telemetry off cannot resurrect their `true`.
//!   The version is what makes the first launch after `alter-zero update`
//!   ping once more that day (`telemetry::should_ping`): the ping reports
//!   which version the install is on, and keyed on the day alone the update
//!   went unreported until midnight UTC.

use std::path::Path;
use std::process::{Command, Stdio};

use ratatui::text::Line;

use alter_zero::telemetry::{self, Delivery, Machine, Ping, Platform, TelemetryFile, machine};
use alter_zero::term::ssh;
use alter_zero::ui;

use super::workers::spawn_telemetry_ping;
use super::{Session, config, host, update_cli};

impl Session<'_> {
    /// Start the day's telemetry, once per launch, after the first frame is
    /// queued.
    pub(crate) fn start_telemetry(&mut self) {
        self.telemetry_tick();
    }

    /// A turn start's day rollover: a session kept open across midnight
    /// counts on the new day too. This app idles in a terminal all day, so a
    /// launch-only ping would undercount exactly its heaviest users.
    ///
    /// Cheap on the common path — the day this session already attempted is
    /// held in memory, so a turn that is not the first of a new day costs a
    /// date read and a string compare and touches no file. That memory is
    /// also the bound on a *failing* collector: one attempt per UTC day per
    /// session rather than one per turn, with the file's `last_ping_day`
    /// (written only on a `2xx`) still retrying at the next launch.
    pub(crate) fn telemetry_day_check(&mut self) {
        // A headless run sends nothing: its notice could never be shown
        // before the send (docs/cli/headless.md).
        if self.headless || !self.app.settings().telemetry_active() {
            return;
        }
        if self.telemetry_attempted.as_deref() == Some(host::utc_day().as_str()) {
            return;
        }
        self.telemetry_tick();
    }

    /// The `/settings` **Telemetry** row moved: record the choice in
    /// `telemetry.json` (its own file — a user's preference, not a
    /// directory's, `docs/config/per-directory-state.md`) and, if it was just turned
    /// on, take today's step. Turning it off sends nothing more; a result
    /// already in flight still records its day, which the read-modify-write
    /// keeps from resurrecting the `true` the user just cleared.
    pub(crate) fn apply_telemetry_setting(&mut self) {
        let enabled = self.app.settings().telemetry;
        config::update_telemetry_file(config::telemetry_json_path().as_deref(), |file| {
            file.enabled = enabled;
        });
        self.telemetry_tick();
        // The announcements hang on this row (docs/distribution/announcements.md).
        self.announcements_tick();
    }

    /// The worker delivered today's ping: record the day and the version it
    /// carried, so the next launch today on this version sends nothing. The
    /// file's one writer is this loop thread.
    pub(crate) fn on_telemetry_result(&mut self, delivered: &Delivery) {
        config::update_telemetry_file(config::telemetry_json_path().as_deref(), |file| {
            file.record_ping(&delivered.day, &delivered.version);
        });
    }

    /// The one path to a ping: mint the id if this install has none, show the
    /// disclosure if this install is owed it, then send when today's has not
    /// gone yet. Every caller — the launch, a turn's day rollover, the
    /// `/settings` row — goes through here, which is what makes "no ping
    /// before the notice" a property of the code rather than a habit.
    ///
    /// Silent and side-effect-free when telemetry is not active, so the
    /// callers need no guard of their own.
    fn telemetry_tick(&mut self) {
        if !self.app.settings().telemetry_active() {
            return;
        }
        let Some(path) = config::telemetry_json_path() else {
            return;
        };
        let file = config::update_telemetry_file(Some(&path), |file| {
            file.install_id_or_mint(host::random_bytes());
        });
        // Said before the first ping, and again before the first one that
        // carries more.
        if file.notice_due() {
            self.commit_telemetry_notice(file.last_ping_day.is_some());
            config::update_telemetry_file(Some(&path), |file| {
                file.notice_version = telemetry::NOTICE_VERSION;
            });
        }
        self.send_ping_if_due(&file);
    }

    /// Spawn the send when `telemetry::should_ping` says today's has not been
    /// delivered from this version — the first launch after an update pings
    /// once more that day — and remember that this session tried. The
    /// payload is `telemetry::Ping` and nothing else: the id the file holds,
    /// this build and its system ([`platform`]), and the machine
    /// ([`about_this_machine`]). The worker gathers them, so nothing on the
    /// loop waits for a file, a walk through `/proc` or a command.
    fn send_ping_if_due(&mut self, file: &TelemetryFile) {
        let today = host::utc_day();
        let version = env!("CARGO_PKG_VERSION");
        if !telemetry::should_ping(file, &today, version) {
            return;
        }
        let Some(id) = file.install_id.as_deref().filter(|id| {
            // A file whose id will not validate is one the collector would
            // refuse anyway, and a refused ping counts nobody.
            telemetry::is_valid_install_id(id)
        }) else {
            return;
        };
        let id = id.to_string();
        let answered = self.term.terminal_name().map(str::to_string);
        let ping = move || Ping::new(&id, platform(), about_this_machine(answered.as_deref()));
        // Marked before the spawn, not after the answer: this is "we tried
        // today", the bound on a collector that never answers.
        self.telemetry_attempted = Some(today.clone());
        spawn_telemetry_ping(
            config::telemetry_endpoint(),
            ping,
            today,
            self.telemetry_tx.clone(),
        );
    }

    /// Commit the disclosure as scrollback chrome under the banner: framed
    /// and wrapped to the terminal (`ui::telemetry_notice_lines`) over a
    /// blank spacer, through the same queue the banner rides, so the next
    /// draw flushes both in one frame. Chrome, never `history`; a purge
    /// rebuild does not re-emit it. `changed` for an install that has pinged
    /// before.
    fn commit_telemetry_notice(&mut self, changed: bool) {
        let width = self.term.screen().width;
        self.term
            .insert_before(ui::telemetry_notice_lines(width, changed));
        self.term.insert_before(vec![Line::default()]);
    }
}

/// This build and the platform it runs on, as a ping and an announcement's
/// answer both name them: the file reads the pure parsers in [`telemetry`]
/// cannot do.
///
/// - **Linux**: the distribution's `ID` and its `VERSION_ID`, from the first
///   of [`telemetry::OS_RELEASE_PATHS`] that opens (systemd's own search
///   order). One read serves both, since they are two keys of one file.
///   Neither file readable is [`telemetry::DEFAULT_DISTRO`] with no version —
///   the spec's own default, and the honest answer for a minimal container.
/// - **macOS**: the system's `ProductVersion`, and no distribution: macOS has
///   no such thing, and a placeholder would only be a bucket the dashboard
///   has to explain away.
/// - **Anything else**: neither. Reading Windows' version needs a registry
///   crate or a subprocess, and neither is worth a startup cost here yet.
pub(crate) fn platform() -> Platform {
    let (distro, os_version) = system();
    Platform::new(
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        distro.as_deref(),
        os_version.as_deref(),
    )
}

/// The distribution and the system's version ([`platform`]).
fn system() -> (Option<String>, Option<String>) {
    // Runtime `cfg!` rather than `#[cfg]` blocks, so every branch is compiled
    // — and type-checked — on every platform.
    if cfg!(target_os = "linux") {
        for path in telemetry::OS_RELEASE_PATHS {
            if let Ok(contents) = std::fs::read_to_string(path) {
                return (
                    telemetry::distro_from_os_release(&contents),
                    telemetry::os_version_from_os_release(&contents),
                );
            }
        }
        return (Some(telemetry::DEFAULT_DISTRO.to_string()), None);
    }
    if cfg!(target_os = "macos") {
        let version = std::fs::read_to_string(telemetry::MACOS_VERSION_PLIST)
            .ok()
            .and_then(|contents| telemetry::macos_version_from_plist(&contents));
        return (None, version);
    }
    (None, None)
}

/// What a ping says of the machine (`telemetry::machine`), `answered` being
/// the name the terminal gave the startup read. Each fact is a variable or a
/// file, but for a Mac's memory ([`memory`]).
fn about_this_machine(answered: Option<&str>) -> Machine {
    let var = |name: &str| std::env::var(name).ok();
    let exists = |path: &str| Path::new(path).exists();
    let exe = update_cli::running_binary().unwrap_or_default();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let over_ssh = ssh::over_ssh(|name| std::env::var_os(name)) || ssh::under_sshd();
    Machine::new(
        machine::terminal_name(var, answered),
        machine::install_method(&exe, exists),
        std::thread::available_parallelism()
            .ok()
            .map(std::num::NonZero::get),
        memory(),
        machine::runs_in(var, exists, &kernel, over_ssh),
    )
}

/// The machine's memory in bytes. Linux has it in a file. macOS has it in
/// none, and asking its kernel takes unsafe code, so `sysctl` is run, by its
/// full path. On Windows it takes more than either.
fn memory() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let contents = std::fs::read_to_string("/proc/meminfo").ok()?;
        return machine::memory_from_meminfo(&contents);
    }
    if cfg!(target_os = "macos") {
        let output = Command::new("/usr/sbin/sysctl")
            .args(["-n", "hw.memsize"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        return String::from_utf8(output.stdout).ok()?.trim().parse().ok();
    }
    None
}
