//! Update check — **once a day, is there a newer release?** (`docs/distribution/update.md`)
//!
//! Pure half: the `update.json` format ([`UpdateFile`]), the version grammar
//! and ordering ([`Version`], [`is_newer`]), the tag read off GitHub's
//! `/releases/latest` redirect ([`version_from_release_url`]), the once-a-day
//! decisions ([`should_check`], [`notice_due`]), the URLs built off the
//! repository ([`latest_url`], [`release_page_url`], [`installer_url`]), the
//! environment predicate ([`enabled_by_env`]), the card's text ([`notice`]),
//! the two guards `alter-zero update` needs ([`is_cargo_build_dir`], and
//! [`package_manager`] for an install npm or its kin own — whose own command,
//! [`update_command`], the card names instead; `docs/distribution/npm.md`). No
//! clock, no filesystem, no network: the boundary (`tui::update`) reads the
//! UTC date, does the read-modify-write over the file and spawns the request
//! — the one impure function here, [`fetch_latest`], is what that worker
//! thread calls.

use std::cmp::Ordering;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::APP_NAME;

/// The file's name under the config home: `{config_home}/update.json` — its
/// own file, per user, like `telemetry.json` (`docs/config/per-directory-state.md`).
pub const UPDATE_FILE_NAME: &str = "update.json";

/// The app's own on/off switch for a run (`0`/`false`/`no`/`off` = off, the
/// grammar every `ALTER_ZERO_*` flag uses). Seeds the `/settings` row; never
/// written back.
pub const UPDATE_ENV: &str = "ALTER_ZERO_UPDATE_CHECK";

/// Overrides [`DEFAULT_REPO_URL`] for a run — a fork, or the smoke suite's
/// stand-in server (`scripts/release/release_server.py`).
pub const REPO_URL_ENV: &str = "ALTER_ZERO_UPDATE_URL";

/// The repository whose releases are checked: Cargo.toml's own `repository`,
/// so a fork that edits the manifest checks its own releases.
pub const DEFAULT_REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// The one-line installer's name at the repository root, and the branch it
/// is served from ([`installer_url`]).
pub const INSTALLER_FILE: &str = "install.sh";
pub const INSTALLER_BRANCH: &str = "main";

/// The npm package that installs the binary — `npm/package.json`'s name
/// (`docs/distribution/npm.md`), which every package manager's update command names.
pub const NPM_PACKAGE: &str = "@linuztx/alter-zero";

/// A JavaScript package manager that can install [`NPM_PACKAGE`] — and then
/// owns the binary it unpacked, so its own command updates it, never
/// `alter-zero update`: a file replaced behind the manager's back is put
/// back by its next install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl PackageManager {
    /// The manager's name as its own users write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "Yarn",
            Self::Bun => "Bun",
        }
    }
}

/// Which package manager installed the binary at `exe` (the boundary's
/// `current_exe()`), or `None` when none did. Every one of them unpacks the
/// platform package's binary under a `node_modules` directory — nested under
/// the launcher (npm), hoisted (Bun, Yarn) or in pnpm's store — so that
/// component is the tell, and the layout around it names the manager:
/// pnpm's store is `node_modules/.pnpm`, Bun's global packages live under
/// `~/.bun`, Yarn classic's under `…/yarn/global/node_modules`; any other
/// `node_modules` is npm's. The path rather than an environment variable the
/// launcher sets: it holds however the binary was started, and it leaks
/// nothing into the environment of every command the agent runs.
#[must_use]
pub fn package_manager(exe: &Path) -> Option<PackageManager> {
    let parts: Vec<&std::ffi::OsStr> = exe
        .components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    if !parts.iter().any(|part| *part == "node_modules") {
        return None;
    }
    if parts.iter().any(|part| *part == ".pnpm") {
        return Some(PackageManager::Pnpm);
    }
    if parts.iter().any(|part| *part == ".bun") {
        return Some(PackageManager::Bun);
    }
    if parts
        .windows(3)
        .any(|run| run[0] == "yarn" && run[1] == "global" && run[2] == "node_modules")
    {
        return Some(PackageManager::Yarn);
    }
    Some(PackageManager::Npm)
}

/// The command that updates this install: `{bin} update`, naming the
/// program as it was run (`az update`, `alter-zero update`:
/// [`crate::cli::bin_name`]), or — for an install a package manager owns —
/// that manager's own, installing the newest [`NPM_PACKAGE`].
#[must_use]
pub fn update_command(bin: &str, manager: Option<PackageManager>) -> String {
    match manager {
        None => format!("{bin} update"),
        Some(PackageManager::Npm) => format!("npm install -g {NPM_PACKAGE}@latest"),
        Some(PackageManager::Pnpm) => format!("pnpm add -g {NPM_PACKAGE}@latest"),
        Some(PackageManager::Yarn) => format!("yarn global add {NPM_PACKAGE}@latest"),
        Some(PackageManager::Bun) => format!("bun add -g {NPM_PACKAGE}@latest"),
    }
}

/// What `update.json` holds: the switch, the last day a check ran, the
/// newest version that check saw, and the last day the card was shown.
///
/// Every field is written on every save — a status file the user may open —
/// and every field is optional on the way in ([`Self::parse`] is lenient), so
/// a partial, hand-edited or corrupt file reads as the defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateFile {
    /// The user's standing choice — `true` until turned off (`/settings` →
    /// Update check). The environment can override it for a run
    /// ([`enabled_by_env`]) without moving it.
    pub enabled: bool,
    /// The UTC date (`YYYY-MM-DD`) of the last check that ran, delivered or
    /// not — one request per day per install is the promise, so a failed
    /// check is not retried until tomorrow.
    pub last_check_day: Option<String>,
    /// The newest release the last successful check saw, as a bare version
    /// (`0.2.0`, no `v`). Kept across failed checks: what was known stays
    /// known.
    pub latest: Option<String>,
    /// The UTC date the card was last committed under the banner, so a
    /// pending update is mentioned once a day — not once per launch, and not
    /// once ever.
    pub notice_day: Option<String>,
}

impl Default for UpdateFile {
    fn default() -> Self {
        Self {
            enabled: true,
            last_check_day: None,
            latest: None,
            notice_day: None,
        }
    }
}

impl UpdateFile {
    /// Parse an `update.json` body, best-effort: malformed, empty or
    /// wrongly-typed JSON yields the defaults, so a bad file costs at most
    /// one extra check.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Serialize to pretty JSON for writing back — every field, always.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Note that a check ran on `day`, and what it found when it succeeded.
    /// A failed check (`None`) still stamps the day — the once-a-day bound is
    /// on attempts — and leaves the last known version alone.
    pub fn record_check(&mut self, day: &str, latest: Option<&str>) {
        self.last_check_day = Some(day.to_string());
        if let Some(latest) = latest {
            self.latest = Some(latest.to_string());
        }
    }

    /// Note that the card was committed on `day`.
    pub fn record_notice(&mut self, day: &str) {
        self.notice_day = Some(day.to_string());
    }
}

/// A release version: `major.minor.patch` with an optional pre-release
/// (`0.2.0-rc.1`). Orders as semver 2.0 does — a pre-release sorts *before*
/// its release, identifiers compare numerically when both are numbers and
/// as text otherwise, a numeric identifier before an alphanumeric one, and
/// a longer identifier list after a shorter equal prefix. Build metadata is
/// dropped at the parse; it never orders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(a), Some(b)) => compare_pre_release(a, b),
            })
    }
}

/// Semver's pre-release ordering over two dot-separated identifier lists.
fn compare_pre_release(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

/// A numeric identifier: digits only, no leading zero unless it is `0`.
fn numeric_part(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if part.len() > 1 && part.starts_with('0') {
        return None;
    }
    part.parse().ok()
}

/// Parse `X.Y.Z`, `vX.Y.Z`, with an optional `-pre` and an ignored `+build`
/// — the shapes a release tag and Cargo.toml's `version` come in. Anything
/// else is `None`, and `None` is never newer than anything ([`is_newer`]).
#[must_use]
pub fn parse_version(text: &str) -> Option<Version> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let text = text.split_once('+').map_or(text, |(core, _build)| core);
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    if let Some(pre) = pre
        && (pre.is_empty()
            || !pre.split('.').all(|id| {
                !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
    {
        return None;
    }
    let mut parts = core.split('.');
    let major = numeric_part(parts.next()?)?;
    let minor = numeric_part(parts.next()?)?;
    let patch = numeric_part(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some(Version {
        major,
        minor,
        patch,
        pre: pre.map(str::to_string),
    })
}

/// Whether `latest` is a release newer than `current` — both parsed as
/// versions, so `0.10.0` beats `0.9.0` and a build ahead of the last release
/// (a dev checkout) is never told to update. Unparseable input on either
/// side is `false`: a check that cannot be read must not nag.
#[must_use]
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(current), Some(latest)) => latest > current,
        _ => false,
    }
}

/// The version a release page's URL names — GitHub answers
/// `/releases/latest` with a redirect to `/releases/tag/vX.Y.Z`, and this
/// reads the tag off wherever that redirect ended, ignoring a query string
/// or fragment. `None` for a URL that is not a versioned release page.
#[must_use]
pub fn version_from_release_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let tag = path.rsplit_once("/releases/tag/")?.1.trim_end_matches('/');
    parse_version(tag)?;
    Some(tag.strip_prefix('v').unwrap_or(tag).to_string())
}

/// Whether a check is due: none has run on `today` (the boundary's UTC
/// date, `YYYY-MM-DD`). Attempts, not successes — see [`UpdateFile::record_check`].
#[must_use]
pub fn should_check(file: &UpdateFile, today: &str) -> bool {
    file.last_check_day.as_deref() != Some(today)
}

/// The version the card should announce, if any: the newest known release
/// is newer than `current` and the card has not been shown `today`.
#[must_use]
pub fn notice_due(file: &UpdateFile, current: &str, today: &str) -> Option<String> {
    let latest = file.latest.as_deref()?;
    if file.notice_day.as_deref() == Some(today) || !is_newer(current, latest) {
        return None;
    }
    Some(latest.to_string())
}

fn trimmed(repo: &str) -> &str {
    repo.trim_end_matches('/')
}

/// The URL whose redirect names the newest release: `{repo}/releases/latest`.
#[must_use]
pub fn latest_url(repo: &str) -> String {
    format!("{}/releases/latest", trimmed(repo))
}

/// A release's own page: `{repo}/releases/tag/vX.Y.Z`.
#[must_use]
pub fn release_page_url(repo: &str, version: &str) -> String {
    let version = version.strip_prefix('v').unwrap_or(version);
    format!("{}/releases/tag/v{version}", trimmed(repo))
}

/// Where the one-line installer is fetched from: GitHub serves a
/// repository's files from `raw.githubusercontent.com`, so a `github.com`
/// repository maps there (on [`INSTALLER_BRANCH`]); any other base — a
/// stand-in server — serves it beside its releases at `{base}/install.sh`.
#[must_use]
pub fn installer_url(repo: &str) -> String {
    let repo = trimmed(repo);
    match repo.strip_prefix("https://github.com/") {
        Some(slug) => {
            format!("https://raw.githubusercontent.com/{slug}/{INSTALLER_BRANCH}/{INSTALLER_FILE}")
        }
        None => format!("{repo}/{INSTALLER_FILE}"),
    }
}

/// What the environment says about the check for this run, given the raw
/// value of [`UPDATE_ENV`] (`None` when unset): `0`/`false`/`no`/`off` is
/// `Some(false)`, any other set value `Some(true)`, unset `None` — defer to
/// the file's `enabled`. Seeds the `/settings` row; never written back.
#[must_use]
pub fn enabled_by_env(value: Option<&str>) -> Option<bool> {
    value.map(|v| {
        !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
    })
}

/// The card's text (`ui::update_notice_lines` frames and wraps it): both
/// versions, the release page, how to update, and the opt-out. Pass
/// [`update_command`]'s result on Unix, or an empty command on Windows to
/// direct the user to the ZIP instead. Inline markdown marks labels and
/// commands; the blank line separates the news from the opt-out.
#[must_use]
pub fn notice(current: &str, latest: &str, repo: &str, command: &str) -> String {
    let current = current.strip_prefix('v').unwrap_or(current);
    let latest = latest.strip_prefix('v').unwrap_or(latest);
    let page = release_page_url(repo, latest);
    let instructions = if command.is_empty() {
        "download the Windows ZIP from the release page and replace `alter-zero.exe`".to_string()
    } else {
        format!("run `{command}`, then restart.")
    };
    format!(
        "{APP_NAME} **v{latest}** is out — you are running v{current}.\n\
         **What's new** {page}\n\
         **Update** {instructions}\n\n\
         **Turn off** `/settings → Update check` or `{UPDATE_ENV}=0`"
    )
}

/// Whether an executable sits in a `cargo` build directory —
/// `target/{profile}/` or `target/{triple}/{profile}/`, for each profile this
/// crate builds in: `debug`, `release` and `dist`, the one a release ships
/// (`docs/performance/binary-size.md`) — which is a checkout, not an install:
/// `alter-zero update` refuses to overwrite one with a release binary and
/// points at `git pull && cargo build`.
#[must_use]
pub fn is_cargo_build_dir(exe: &Path) -> bool {
    let is =
        |dir: Option<&Path>, name: &str| dir.and_then(Path::file_name).is_some_and(|n| n == name);
    let profile = exe.parent();
    if !["debug", "release", "dist"]
        .into_iter()
        .any(|name| is(profile, name))
    {
        return false;
    }
    let above = profile.and_then(Path::parent);
    is(above, "target") || is(above.and_then(Path::parent), "target")
}

/// Whether a fetched body is the one-line installer rather than whatever a
/// captive portal or an error page served with a `200`: the shebang, the
/// closing `main "$@"` call, and the variable `alter-zero update` hands it.
#[must_use]
pub fn looks_like_installer(text: &str) -> bool {
    text.starts_with("#!/bin/sh")
        && text.contains("\nmain \"$@\"")
        && text.contains("ALTER_ZERO_INSTALL_DIR")
}

/// Fetch the one-line installer's text from [`installer_url`] — the
/// boundary function `alter-zero update` calls before running it from a
/// file. A body that does not [`looks_like_installer`] is refused: `sh`
/// would run an HTML page as a script and exit 0.
///
/// # Errors
/// The transport error, a non-`2xx` answer, or a body that is not the
/// installer, as text.
pub fn fetch_installer(repo: &str, current_version: &str) -> Result<String, String> {
    let url = installer_url(repo);
    let client =
        crate::llm::http_client(crate::llm::openai::NET_OP_TIMEOUT).map_err(|e| e.to_string())?;
    let response = client
        .get(&url)
        .header("user-agent", crate::telemetry::user_agent(current_version))
        .send()
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{url} answered {status}"));
    }
    let text = response.text().map_err(|e| e.to_string())?;
    if !looks_like_installer(&text) {
        return Err(format!("{url} did not serve the installer"));
    }
    Ok(text)
}

/// Ask the repository for its newest release — the boundary function the
/// worker thread (and `alter-zero update`) calls. One `HEAD` request to
/// [`latest_url`], following GitHub's redirect to the release's page and
/// reading the tag off where it landed: no API (so no rate limit), no body,
/// no identifier beyond the `alter-zero/{version}` user agent every request
/// carries. Rides the shared cached client (`llm::http_client`), so the
/// check adds no second connection pool to a process that idles all day.
///
/// # Errors
/// The transport error, a non-`2xx` answer (a repository with no release
/// yet answers 404), or a final URL that names no version, as text.
pub fn fetch_latest(repo: &str, current_version: &str) -> Result<String, String> {
    let url = latest_url(repo);
    let client =
        crate::llm::http_client(crate::llm::openai::NET_OP_TIMEOUT).map_err(|e| e.to_string())?;
    let response = client
        .head(&url)
        .header("user-agent", crate::telemetry::user_agent(current_version))
        .send()
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{url} answered {status}"));
    }
    let landed = response.url().as_str();
    version_from_release_url(landed).ok_or_else(|| format!("no release tag in {landed}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn versions_parse_with_or_without_the_v_and_ignore_build_metadata() {
        let v = parse_version("0.1.0").expect("plain");
        assert_eq!((v.major, v.minor, v.patch), (0, 1, 0));
        assert!(v.pre.is_none());
        assert_eq!(
            parse_version("v0.1.0"),
            parse_version("0.1.0"),
            "the tag's v is noise"
        );
        assert_eq!(
            parse_version("1.2.3+build.7"),
            parse_version("1.2.3"),
            "build metadata never orders"
        );
        let pre = parse_version("0.2.0-rc.1").expect("pre-release");
        assert_eq!(pre.pre.as_deref(), Some("rc.1"));
        for bad in [
            "", "0.1", "0.1.0.0", "a.b.c", "1.2.3-", "01.0.0", "v", "0.1.0 ",
        ] {
            assert!(parse_version(bad).is_none(), "{bad:?} must not parse");
        }
    }

    #[test]
    fn a_pre_release_is_older_than_its_release_and_orders_by_identifier() {
        let v = |s: &str| parse_version(s).unwrap();
        assert!(v("0.2.0-rc.1") < v("0.2.0"));
        assert!(v("0.2.0-alpha") < v("0.2.0-beta"));
        assert!(
            v("0.2.0-rc.9") < v("0.2.0-rc.10"),
            "numeric identifiers compare as numbers"
        );
        assert!(
            v("0.2.0-rc.1") < v("0.2.0-rc.1.1"),
            "a longer identifier list is later"
        );
        assert!(
            v("0.2.0-1") < v("0.2.0-a"),
            "numeric identifiers sort before alphanumeric"
        );
        assert!(
            v("0.1.9") < v("0.2.0-rc.1"),
            "a pre-release of a later version is still later"
        );
    }

    #[test]
    fn is_newer_compares_semver_not_strings() {
        assert!(
            is_newer("0.9.0", "0.10.0"),
            "0.10 > 0.9 as numbers, not as text"
        );
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(
            !is_newer("0.2.0", "0.1.9"),
            "a dev build ahead of the last release"
        );
        assert!(!is_newer("0.2.0-rc.1", "0.1.9"));
        assert!(
            is_newer("0.2.0-rc.1", "0.2.0"),
            "the release supersedes its candidate"
        );
        assert!(!is_newer("0.1.0", "latest"), "garbage is never newer");
        assert!(!is_newer("garbage", "0.2.0"), "…and never a baseline");
    }

    #[test]
    fn the_release_tag_is_read_off_the_redirects_final_url() {
        assert_eq!(
            version_from_release_url("https://github.com/linuztx/alter-zero/releases/tag/v0.2.0"),
            Some("0.2.0".to_string())
        );
        assert_eq!(
            version_from_release_url("http://127.0.0.1:8000/releases/tag/v9.9.9?x=1"),
            Some("9.9.9".to_string()),
            "a query string is not part of the tag"
        );
        assert_eq!(
            version_from_release_url(
                "https://github.com/linuztx/alter-zero/releases/tag/v0.2.0-rc.1"
            ),
            Some("0.2.0-rc.1".to_string())
        );
        for url in [
            "https://github.com/linuztx/alter-zero/releases",
            "https://github.com/linuztx/alter-zero/releases/latest",
            "https://github.com/linuztx/alter-zero/releases/tag/nightly",
            "https://github.com/linuztx/alter-zero/releases/tag/",
            "",
        ] {
            assert_eq!(version_from_release_url(url), None, "{url:?}");
        }
    }

    #[test]
    fn a_check_is_due_once_per_utc_day() {
        let mut file = UpdateFile::default();
        assert!(should_check(&file, "2026-09-12"), "never checked");
        file.record_check("2026-09-12", Some("0.2.0"));
        assert!(!should_check(&file, "2026-09-12"), "checked today");
        assert!(should_check(&file, "2026-09-13"), "a new day");
        assert_eq!(file.latest.as_deref(), Some("0.2.0"));
        file.record_check("2026-09-13", None);
        assert_eq!(file.last_check_day.as_deref(), Some("2026-09-13"));
        assert_eq!(
            file.latest.as_deref(),
            Some("0.2.0"),
            "a failed check keeps what it knew"
        );
    }

    #[test]
    fn the_notice_is_due_when_a_newer_release_is_known_and_not_shown_today() {
        let mut file = UpdateFile::default();
        assert_eq!(
            notice_due(&file, "0.1.0", "2026-09-12"),
            None,
            "nothing known yet"
        );
        file.record_check("2026-09-12", Some("0.1.0"));
        assert_eq!(notice_due(&file, "0.1.0", "2026-09-12"), None, "up to date");
        file.record_check("2026-09-12", Some("0.2.0"));
        assert_eq!(
            notice_due(&file, "0.1.0", "2026-09-12"),
            Some("0.2.0".to_string()),
            "newer and never shown"
        );
        file.record_notice("2026-09-12");
        assert_eq!(
            notice_due(&file, "0.1.0", "2026-09-12"),
            None,
            "shown today already"
        );
        assert_eq!(
            notice_due(&file, "0.1.0", "2026-09-13"),
            Some("0.2.0".to_string()),
            "once a day, not once ever — the user still has not updated"
        );
        assert_eq!(
            notice_due(&file, "0.2.0", "2026-09-13"),
            None,
            "updated: quiet again"
        );
        assert_eq!(
            notice_due(&file, "0.3.0-dev", "2026-09-13"),
            None,
            "a build ahead of the release is never nagged"
        );
    }

    #[test]
    fn update_json_round_trips_and_reads_a_bad_file_as_defaults() {
        let mut file = UpdateFile::default();
        assert!(file.enabled, "opt-out: on by default");
        file.enabled = false;
        file.record_check("2026-09-12", Some("0.2.0"));
        file.record_notice("2026-09-12");
        let back = UpdateFile::parse(&file.to_json());
        assert_eq!(back, file);
        let json = file.to_json();
        for key in ["enabled", "last_check_day", "latest", "notice_day"] {
            assert!(
                json.contains(&format!("\"{key}\"")),
                "every field written: {json}"
            );
        }
        assert_eq!(UpdateFile::parse(""), UpdateFile::default());
        assert_eq!(UpdateFile::parse("{not json"), UpdateFile::default());
        assert_eq!(
            UpdateFile::parse(r#"{"enabled": "yes"}"#),
            UpdateFile::default(),
            "wrong type"
        );
        let partial = UpdateFile::parse(r#"{"latest": "0.2.0"}"#);
        assert!(partial.enabled && partial.latest.as_deref() == Some("0.2.0"));
    }

    #[test]
    fn urls_are_built_off_the_repository() {
        let repo = "https://github.com/linuztx/alter-zero";
        assert_eq!(
            latest_url(repo),
            "https://github.com/linuztx/alter-zero/releases/latest"
        );
        assert_eq!(
            release_page_url(repo, "0.2.0"),
            "https://github.com/linuztx/alter-zero/releases/tag/v0.2.0"
        );
        assert_eq!(
            installer_url(repo),
            "https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh",
            "GitHub serves raw files from another host"
        );
        assert_eq!(
            installer_url("https://github.com/linuztx/alter-zero/"),
            "https://raw.githubusercontent.com/linuztx/alter-zero/main/install.sh",
            "a trailing slash is tolerated"
        );
        assert_eq!(
            installer_url("http://127.0.0.1:8000"),
            "http://127.0.0.1:8000/install.sh",
            "a stand-in server serves it beside the releases"
        );
        assert_eq!(
            latest_url("http://127.0.0.1:8000/"),
            "http://127.0.0.1:8000/releases/latest"
        );
        assert_eq!(DEFAULT_REPO_URL, repo, "the manifest's repository");
    }

    #[test]
    fn enabled_by_env_uses_the_apps_on_off_grammar() {
        assert_eq!(enabled_by_env(None), None, "unset: the file decides");
        for off in ["0", "false", "no", "off", " OFF "] {
            assert_eq!(enabled_by_env(Some(off)), Some(false), "{off:?}");
        }
        for on in ["1", "true", "yes", "", "anything"] {
            assert_eq!(enabled_by_env(Some(on)), Some(true), "{on:?}");
        }
    }

    #[test]
    fn the_notice_names_both_versions_the_release_page_the_command_and_the_opt_out() {
        let text = notice(
            "0.1.0",
            "0.2.0",
            DEFAULT_REPO_URL,
            &update_command("alter-zero", None),
        );
        assert!(
            text.starts_with(crate::APP_NAME),
            "speaks the app's name first: {text}"
        );
        assert!(text.contains("**v0.2.0**"), "{text}");
        assert!(text.contains("v0.1.0"), "{text}");
        assert!(
            text.contains("https://github.com/linuztx/alter-zero/releases/tag/v0.2.0"),
            "{text}"
        );
        assert!(text.contains("`alter-zero update`"), "{text}");
        assert!(text.contains("`/settings → Update check`"), "{text}");
        assert!(text.contains(&format!("`{UPDATE_ENV}=0`")), "{text}");
        assert_eq!(
            text.matches("\n\n").count(),
            1,
            "one blank line separates the opt-out"
        );
    }

    #[test]
    fn the_update_command_names_the_program_as_it_was_run() {
        // Run as `az`, the card says `az update`: the command the user typed
        // is the one sure to be on their PATH (docs/distribution/update.md).
        assert_eq!(update_command("az", None), "az update");
        let text = notice(
            "0.1.0",
            "0.2.0",
            DEFAULT_REPO_URL,
            &update_command("az", None),
        );
        assert!(
            text.contains("**Update** run `az update`, then restart."),
            "{text}"
        );
    }

    #[test]
    fn the_notice_points_to_the_windows_zip_when_there_is_no_update_command() {
        let text = notice("0.1.0", "0.2.0", DEFAULT_REPO_URL, "");
        assert!(
            text.contains("**Update** download the Windows ZIP from the release page"),
            "{text}"
        );
        assert!(!text.contains("run ``"), "{text}");
    }

    #[test]
    fn a_fetched_installer_must_look_like_the_installer() {
        let real = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/install.sh"))
            .expect("the checkout's install.sh");
        assert!(looks_like_installer(&real), "the real script passes");
        for fake in [
            "",
            "<!DOCTYPE html><html>captive portal</html>",
            "#!/bin/sh\necho hi\n",
            "404: Not Found",
        ] {
            assert!(!looks_like_installer(fake), "{fake:?}");
        }
    }

    #[test]
    fn a_cargo_build_dir_is_recognised() {
        for dev in [
            "/home/u/src/alter-zero/target/debug/alter-zero",
            "/home/u/src/alter-zero/target/release/alter-zero",
            "/home/u/src/alter-zero/target/x86_64-unknown-linux-gnu/release/alter-zero",
            "target/debug/alter-zero",
            // The shipped build's own profile (docs/performance/binary-size.md):
            // `cargo build --profile dist`, and the per-target shape
            // `scripts/release.sh build` leaves.
            "/home/u/src/alter-zero/target/dist/alter-zero",
            "/home/u/src/alter-zero/target/aarch64-unknown-linux-gnu/dist/alter-zero",
        ] {
            assert!(is_cargo_build_dir(Path::new(dev)), "{dev}");
        }
        for installed in [
            "/home/u/.local/bin/alter-zero",
            "/usr/local/bin/alter-zero",
            "/home/u/.cargo/bin/alter-zero",
            "/home/u/target-practice/alter-zero",
            "/home/u/target/alter-zero",
            // A directory merely named like a profile, outside a `target/`.
            "/home/u/dist/alter-zero",
            "/opt/alter-zero/dist/alter-zero",
        ] {
            assert!(!is_cargo_build_dir(Path::new(installed)), "{installed}");
        }
    }

    #[test]
    fn a_package_manager_install_is_known_by_where_it_unpacked_the_binary() {
        for (exe, manager) in [
            // npm nests the platform package under the launcher, wherever
            // the global prefix is: a system Node, nvm, Homebrew.
            (
                "/usr/local/lib/node_modules/@linuztx/alter-zero/node_modules/@linuztx/alter-zero-linux-x64/bin/alter-zero",
                PackageManager::Npm,
            ),
            (
                "/home/u/.nvm/versions/node/v24.11.0/lib/node_modules/@linuztx/alter-zero/node_modules/@linuztx/alter-zero-linux-arm64/bin/alter-zero",
                PackageManager::Npm,
            ),
            (
                "/opt/homebrew/lib/node_modules/@linuztx/alter-zero/node_modules/@linuztx/alter-zero-darwin-arm64/bin/alter-zero",
                PackageManager::Npm,
            ),
            // pnpm unpacks into its store, `node_modules/.pnpm`.
            (
                "/home/u/.local/share/pnpm/global/5/node_modules/.pnpm/@linuztx+alter-zero-linux-x64@0.12.0/node_modules/@linuztx/alter-zero-linux-x64/bin/alter-zero",
                PackageManager::Pnpm,
            ),
            // bun's global packages live under ~/.bun.
            (
                "/home/u/.bun/install/global/node_modules/@linuztx/alter-zero-linux-x64/bin/alter-zero",
                PackageManager::Bun,
            ),
            // Yarn classic's under its global directory.
            (
                "/home/u/.config/yarn/global/node_modules/@linuztx/alter-zero-linux-x64/bin/alter-zero",
                PackageManager::Yarn,
            ),
        ] {
            assert_eq!(package_manager(Path::new(exe)), Some(manager), "{exe}");
        }
        for unmanaged in [
            "/home/u/.local/bin/alter-zero",
            "/usr/bin/alter-zero",
            "/home/u/src/alter-zero/target/release/alter-zero",
            // A directory merely named like one is not one.
            "/home/u/node_modules_backup/alter-zero",
            "/home/u/.pnpm/alter-zero",
            "/home/u/.bun/bin/alter-zero",
        ] {
            assert_eq!(package_manager(Path::new(unmanaged)), None, "{unmanaged}");
        }
    }

    #[test]
    fn each_package_manager_updates_its_own_install() {
        assert_eq!(update_command("alter-zero", None), "alter-zero update");
        for (manager, name, command) in [
            (
                PackageManager::Npm,
                "npm",
                "npm install -g @linuztx/alter-zero@latest",
            ),
            (
                PackageManager::Pnpm,
                "pnpm",
                "pnpm add -g @linuztx/alter-zero@latest",
            ),
            (
                PackageManager::Yarn,
                "Yarn",
                "yarn global add @linuztx/alter-zero@latest",
            ),
            (
                PackageManager::Bun,
                "Bun",
                "bun add -g @linuztx/alter-zero@latest",
            ),
        ] {
            assert_eq!(manager.name(), name);
            // The manager's command names its package, whatever the
            // program was run as.
            assert_eq!(update_command("az", Some(manager)), command);
        }
    }

    #[test]
    fn the_notice_names_the_command_that_updates_this_install() {
        let npm = update_command("alter-zero", Some(PackageManager::Npm));
        let text = notice("0.1.0", "0.2.0", DEFAULT_REPO_URL, &npm);
        assert!(
            text.contains(
                "**Update** run `npm install -g @linuztx/alter-zero@latest`, then restart."
            ),
            "{text}"
        );
        assert!(
            !text.contains("`alter-zero update`"),
            "never the command that would reinstall under node_modules: {text}"
        );
    }

    #[test]
    fn the_npm_package_is_the_one_npm_package_json_publishes() {
        let manifest =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/npm/package.json"))
                .expect("the checkout's npm/package.json");
        let manifest: serde_json::Value = serde_json::from_str(&manifest).expect("valid JSON");
        assert_eq!(manifest["name"], NPM_PACKAGE);
    }
}
