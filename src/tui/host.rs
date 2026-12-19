//! Host facts gathered at the I/O boundary — the impurities the pure library
//! never sees.
//!
//! `App` and `ui` are pure: they take a timestamp, a date, an OS string as
//! *values* (the `App::set_clock` pattern), so every read of the real world
//! funnels through here. Nothing in this module renders or decides anything;
//! each function answers one question about the machine we happen to be
//! running on.
//!
//! - the wall clock: [`local_timestamp`] (the Ctrl+O transcript's stamp,
//!   `docs/rendering/timestamps.md`), [`utc_stamp`] (rollout write stamps,
//!   `docs/sessions/resume.md`), [`unix_secs`] (input-history `ts`,
//!   `docs/input/history-persistence.md`),
//! - the agent's environment context: [`local_date`], [`os_context`] and
//!   [`user_context`] (`docs/context/environment.md`),
//! - process identity: [`process_uid`] (the background tasks root,
//!   `docs/tools/background.md`, and the environment's `User` line) and
//!   [`session_id`],
//! - telemetry (`docs/distribution/telemetry.md`): [`utc_day`] (the once-a-day key) and
//!   [`random_bytes`] (the install id's entropy).

use std::path::PathBuf;

use alter_zero::llm;

/// The platform's home variable. A native Windows process must not pick up
/// an MSYS or Git Bash `HOME` instead of its Windows profile.
#[cfg(windows)]
pub(crate) const HOME_ENV: &str = "USERPROFILE";
#[cfg(unix)]
pub(crate) const HOME_ENV: &str = "HOME";

/// An absolute user home, or no home. In particular, an empty or relative
/// environment value must not redirect implicit credentials into the cwd.
pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
}

/// Local wall-clock stamp for recorded items: 12-hour time, no seconds, e.g.
/// `3:20 AM` ([`CLOCK_TIME_FORMAT`](alter_zero::app::CLOCK_TIME_FORMAT), the
/// turn receipt's finish time reads the same). Injected via
/// [`App::set_clock`](alter_zero::app::App::set_clock) and shown **only**
/// under the user's message in the Ctrl+O transcript — the one impurity kept
/// out of the pure library.
pub(crate) fn local_timestamp() -> String {
    chrono::Local::now()
        .format(alter_zero::app::CLOCK_TIME_FORMAT)
        .to_string()
}

/// Local date for the agent's environment context — weekday plus ISO date,
/// e.g. `Sunday 2026-07-19`. Gathered here at the boundary and folded into the
/// system prompt by [`augment_with_environment`] so the agent knows the day
/// (see `docs/context/environment.md`).
///
/// [`augment_with_environment`]: alter_zero::llm::backend::augment_with_environment
pub(crate) fn local_date() -> String {
    chrono::Local::now().format("%A %Y-%m-%d").to_string()
}

/// The OS string for the agent's environment context: the platform
/// (`std::env::consts::OS`) enriched, on Linux, with the distro from
/// `/etc/os-release` — e.g. `linux (Ubuntu 24.04.4 LTS)`. Boundary code (reads
/// the file); the parse is the pure `backend::os_release_name`. Falls back to
/// the bare platform when the file is missing/unreadable or off Linux (see
/// `docs/context/environment.md`).
pub(crate) fn os_context() -> String {
    let os = std::env::consts::OS;
    if os == "linux" {
        let distro = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .ok()
            .and_then(|contents| llm::backend::os_release_name(&contents));
        if let Some(distro) = distro {
            return format!("{os} ({distro})");
        }
    }
    os.to_string()
}

/// The user for the agent's environment context — the account this process
/// runs as, e.g. `root` or `linuztx`, so the agent knows whether it is root
/// (`docs/context/environment.md`). The effective uid decides ([`process_uid`], as
/// `whoami` reports it); the name comes from `/etc/passwd`, else
/// `$USER`/`$LOGNAME`/`$USERNAME` (macOS and directory-service accounts live
/// outside the file). Boundary code (reads the uid, the file and the
/// environment); the label is the pure `backend::user_label`, the parse
/// `backend::passwd_name`.
pub(crate) fn user_context() -> String {
    // Off unix there is no uid to read, and `process_uid`'s path-shape 0
    // there would claim root.
    let uid = cfg!(unix).then(process_uid);
    let name = uid.and_then(passwd_lookup).or_else(|| {
        ["USER", "LOGNAME", "USERNAME"].into_iter().find_map(|key| {
            std::env::var(key)
                .ok()
                .filter(|name| !name.trim().is_empty())
        })
    });
    llm::backend::user_label(uid, name.as_deref())
}

/// `uid`'s name in `/etc/passwd`, streamed a line at a time: the file can be
/// large on a shared host, and a GECOS field in a legacy encoding must not
/// hide the entries after it (hence the lossy decode, never `read_to_string`).
fn passwd_lookup(uid: u32) -> Option<String> {
    use std::io::BufRead;
    let file = std::fs::File::open("/etc/passwd").ok()?;
    std::io::BufReader::new(file)
        .split(b'\n')
        .map_while(Result::ok)
        .find_map(|line| llm::backend::passwd_name(&String::from_utf8_lossy(&line), uid))
}

/// UTC write-time stamp for rollout lines — codex's
/// `YYYY-MM-DDTHH:MM:SS.mmmZ` shape.
pub(crate) fn utc_stamp() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// A unique-enough session id: nanos since the epoch plus the pid, in hex.
/// No uuid dependency — the id is never parsed back (resume goes by path);
/// it only has to keep concurrent instances off each other's files.
pub(crate) fn session_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!("{nanos:x}-{:x}", std::process::id())
}

/// Today's UTC date, `YYYY-MM-DD` — the key the daily telemetry ping is
/// throttled on (`telemetry::should_ping`). UTC rather than local so the
/// client's day and the collector's agree except around midnight, where a
/// second ping is harmless (the collector dedups on the day too).
pub(crate) fn utc_day() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

/// `N` bytes from the OS entropy source — the telemetry install id's
/// material (`TelemetryFile::install_id_or_mint`). Falls back to the clock
/// and pid when the source fails, which should never happen on a real
/// system, so that a failure still yields an id unlikely to collide rather
/// than a shared all-zero one.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let seed = nanos ^ u128::from(std::process::id()).rotate_left(64);
        for (slot, byte) in bytes.iter_mut().zip(seed.to_le_bytes().iter().cycle()) {
            *slot = *byte;
        }
    }
    bytes
}

/// Seconds since the Unix epoch — the `ts` stamped into each history line.
/// Impurity kept at the boundary (the `utc_stamp`/`session_id` pattern).
pub(crate) fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// [`unix_secs`] as the signed seconds the `/usage` page counts in.
pub(crate) fn unix_secs_signed() -> i64 {
    i64::try_from(unix_secs()).unwrap_or(i64::MAX)
}

/// The local clock's offset from UTC, in seconds, at the instant `at` (Unix
/// seconds) — read per instant, so a time across a daylight-saving change
/// reads the right hour. Handed to `App` once (`App::set_local_offset`): the
/// `/usage` page's reset times (`docs/slash-commands/usage.md`).
pub(crate) fn local_offset(at: i64) -> i32 {
    use chrono::{Offset, TimeZone};
    chrono::Local
        .timestamp_opt(at, 0)
        .single()
        .map_or(0, |local| local.offset().fix().local_minus_utc())
}

/// This process's effective uid — the one its permissions are checked
/// against: the stable per-user segment of the background tasks root (Claude
/// Code's `claude-{uid}` pattern, `background::tasks_dir`), and what the
/// environment's `User` line calls root or not ([`user_context`]). Read
/// through rustix's safe `geteuid` (this crate forbids `unsafe`, so no
/// `libc`), on macOS as on Linux: the `/proc/self` owner it replaced answered
/// 0 wherever `/proc` is absent, which on a Linux sandbox without it put every
/// user under one `/tmp/alter-zero-0`.
#[cfg(unix)]
pub(crate) fn process_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Non-unix fallback: no uid concept to read — 0 keeps the path shape.
#[cfg(not(unix))]
pub(crate) fn process_uid() -> u32 {
    0
}
