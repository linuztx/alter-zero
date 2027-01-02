//! What a telemetry ping says about the machine besides its platform
//! (`docs/distribution/telemetry.md` *The machine*): how the app was
//! installed, which terminal it is in, whether that is WSL, a container or
//! an SSH session, and how big the machine is.
//!
//! Pure over what the boundary reads (`tui::telemetry`): the path of the
//! running binary, the environment, two file tests and two numbers. Each
//! answer is a word from a list in this file, a yes, or a size rounded to a
//! power of two, so no path, host name, version or exact size can ride one:
//! a value this file doesn't know reads `other`.

use std::path::Path;

/// The machine's facts as the ping carries them ([`crate::telemetry::Ping`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    /// How this copy was installed ([`install_method`]).
    pub install: String,
    /// The terminal program it runs in ([`terminal`]).
    pub terminal: String,
    /// Inside Windows Subsystem for Linux ([`is_wsl`]).
    pub wsl: bool,
    /// Inside a container ([`is_container`]).
    pub container: bool,
    /// Reached over SSH ([`is_ssh`]).
    pub ssh: bool,
    /// Processor cores, rounded down to a power of two ([`core_band`]).
    pub cores: Option<u16>,
    /// Memory in GiB, rounded to the nearest power of two ([`memory_band`]).
    pub memory_gb: Option<u16>,
}

/// The widest size either band names, and the widest the collector takes.
pub const MAX_BAND: u16 = 1024;

/// How this copy was installed, from the path of the running binary (links
/// resolved): a JavaScript package manager's `node_modules`
/// ([`crate::update::package_manager`]), a checkout's build directory,
/// Cargo's or the install script's own folder, the system one (only the AUR
/// packages put it there) or the Docker image's, which counts only inside
/// `container` since anyone can install there. Anywhere else is `other`:
/// the path itself never leaves this function.
#[must_use]
pub fn install_method(exe: &Path, container: bool) -> &'static str {
    use crate::update::PackageManager;
    match crate::update::package_manager(exe) {
        Some(PackageManager::Npm) => return "npm",
        Some(PackageManager::Pnpm) => return "pnpm",
        Some(PackageManager::Yarn) => return "yarn",
        Some(PackageManager::Bun) => return "bun",
        None => {}
    }
    if crate::update::is_cargo_build_dir(exe) {
        return "source";
    }
    let Some(dir) = exe.parent() else {
        return OTHER;
    };
    if dir.ends_with(".cargo/bin") {
        "cargo"
    } else if dir.ends_with(".local/bin") {
        "script"
    } else if dir == Path::new("/usr/bin") {
        "aur"
    } else if container && dir == Path::new("/usr/local/bin") {
        "docker"
    } else {
        OTHER
    }
}

/// What a fact reads when nothing in this file names it.
const OTHER: &str = "other";

/// The program drawing this terminal, read the way
/// [`crate::links::detect_target_display`] reads it: a multiplexer or an
/// editor's own terminal first, since the variables of the terminal around
/// it reach inside; then `TERM_PROGRAM`, then the variables and `TERM`
/// values of the terminals that set none. A name on no list is `other`,
/// never the name.
#[must_use]
pub fn terminal(var: impl Fn(&str) -> Option<String>) -> &'static str {
    let set = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    let first_set = |list: &[(&str, &'static str)]| {
        list.iter()
            .find(|(name, _)| set(name))
            .map(|(_, slug)| *slug)
    };
    let term = var("TERM").unwrap_or_default();
    let starting = |list: &[(&str, &'static str)]| {
        list.iter()
            .find(|(prefix, _)| term.starts_with(prefix))
            .map(|(_, slug)| *slug)
    };
    first_set(&[
        ("NVIM", "neovim"),
        ("VIM_TERMINAL", "vim"),
        ("INSIDE_EMACS", "emacs"),
        ("TMUX", "tmux"),
        ("ZELLIJ", "zellij"),
        ("STY", "screen"),
    ])
    .or_else(|| starting(&[("tmux", "tmux"), ("screen", "screen")]))
    .or_else(|| {
        var("TERM_PROGRAM")
            .filter(|name| !name.is_empty())
            .map(|name| named_terminal(&name))
    })
    .or_else(|| {
        first_set(&[
            ("TERMINAL_EMULATOR", "jetbrains"),
            ("KITTY_WINDOW_ID", "kitty"),
            ("GHOSTTY_RESOURCES_DIR", "ghostty"),
            ("WEZTERM_PANE", "wezterm"),
            ("ITERM_SESSION_ID", "iterm2"),
            ("ALACRITTY_WINDOW_ID", "alacritty"),
            ("KONSOLE_VERSION", "konsole"),
            ("WT_SESSION", "windows-terminal"),
            ("VTE_VERSION", "vte"),
        ])
    })
    .or_else(|| {
        starting(&[
            ("xterm-kitty", "kitty"),
            ("xterm-ghostty", "ghostty"),
            ("ghostty", "ghostty"),
            ("wezterm", "wezterm"),
            ("alacritty", "alacritty"),
            ("foot", "foot"),
            ("rio", "rio"),
            ("st-", "st"),
            ("linux", "linux-console"),
        ])
    })
    .unwrap_or(OTHER)
}

/// The list's word for a `TERM_PROGRAM`, or `other`.
fn named_terminal(program: &str) -> &'static str {
    let name: String = program
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match name.as_str() {
        "ghostty" => "ghostty",
        "iterm" | "iterm2" | "itermapp" => "iterm2",
        "appleterminal" => "apple-terminal",
        "vscode" => "vscode",
        "warp" | "warpterminal" => "warp",
        "wezterm" => "wezterm",
        "zed" => "zed",
        "kitty" => "kitty",
        "alacritty" => "alacritty",
        "windowsterminal" => "windows-terminal",
        "gnometerminal" | "vte" => "vte",
        "konsole" => "konsole",
        "hyper" => "hyper",
        "tabby" => "tabby",
        "rio" => "rio",
        "herdr" => "herdr",
        "tmux" => "tmux",
        _ => OTHER,
    }
}

/// Whether this is Windows Subsystem for Linux: the variable it sets, or a
/// `kernel` release ([`KERNEL_PATH`]) built by Microsoft, which
/// `sudo` and a scrubbed environment leave standing.
#[must_use]
pub fn is_wsl(var: impl Fn(&str) -> Option<String>, kernel: Option<&str>) -> bool {
    var("WSL_DISTRO_NAME").is_some_and(|name| !name.is_empty())
        || kernel.is_some_and(|release| release.to_ascii_lowercase().contains("microsoft"))
}

/// Whether this is a container: a runtime's `marker` file is there
/// ([`CONTAINER_MARKERS`]), or the `container` variable systemd and podman
/// set is.
#[must_use]
pub fn is_container(var: impl Fn(&str) -> Option<String>, marker: bool) -> bool {
    marker || var("container").is_some_and(|name| !name.is_empty())
}

/// The files Docker and podman leave in every container they start.
pub const CONTAINER_MARKERS: [&str; 2] = ["/.dockerenv", "/run/.containerenv"];

/// Whether the session came in over SSH. The values name addresses, so only
/// that one is set is looked at.
#[must_use]
pub fn is_ssh(var: impl Fn(&str) -> Option<String>) -> bool {
    ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"]
        .into_iter()
        .any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// A core count as its band: the largest power of two it reaches.
#[must_use]
pub fn core_band(cores: usize) -> Option<u16> {
    let cores = cores.min(usize::from(MAX_BAND));
    let exponent = cores.checked_ilog2()?;
    Some(1 << exponent)
}

/// A memory size as its band: the power of two of GiB it is nearest to,
/// halves going up, so the 15.5 GiB a 16 GiB machine reports is 16. Under a
/// GiB is 1.
#[must_use]
pub fn memory_band(bytes: u64) -> Option<u16> {
    /// 1.5 GiB over 1 GiB, the point between two bands.
    const TO_NEAREST: u64 = 3;
    if bytes == 0 {
        return None;
    }
    let gib = (bytes >> 20).saturating_mul(4) / TO_NEAREST / 1024;
    core_band(usize::try_from(gib).unwrap_or(usize::MAX).max(1))
}

/// Where Linux keeps the kernel release [`is_wsl`] reads.
pub const KERNEL_PATH: &str = "/proc/sys/kernel/osrelease";

/// Where Linux keeps [`meminfo_total`]'s line.
pub const MEMINFO_PATH: &str = "/proc/meminfo";

/// The machine's memory in bytes, from `/proc/meminfo`'s `MemTotal` line.
#[must_use]
pub fn meminfo_total(contents: &str) -> Option<u64> {
    let kib = contents
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .trim()
        .strip_suffix("kB")?
        .trim()
        .parse::<u64>()
        .ok()?;
    kib.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn the_install_is_named_from_where_the_binary_sits() {
        for (exe, want) in [
            ("/home/me/.local/bin/alter-zero", "script"),
            (
                "/usr/lib/node_modules/@linuztx/alter-zero/node_modules/@linuztx/alter-zero-linux-x64/bin/alter-zero",
                "npm",
            ),
            (
                "/home/me/.local/share/pnpm/global/5/node_modules/.pnpm/x@1/node_modules/x/bin/alter-zero",
                "pnpm",
            ),
            (
                "/home/me/.bun/install/global/node_modules/x/bin/alter-zero",
                "bun",
            ),
            (
                "/home/me/.config/yarn/global/node_modules/x/bin/alter-zero",
                "yarn",
            ),
            ("/home/me/.cargo/bin/alter-zero", "cargo"),
            (
                "/home/me/src/alter-zero/target/release/alter-zero",
                "source",
            ),
            ("/usr/bin/alter-zero", "aur"),
            ("/usr/local/bin/alter-zero", "other"),
            ("/home/me/secret-project/az", "other"),
            ("/", "other"),
        ] {
            assert_eq!(install_method(Path::new(exe), false), want, "{exe}");
        }
        // The image's own folder, which only counts where there is an image.
        let image = Path::new("/usr/local/bin/alter-zero");
        assert_eq!(install_method(image, true), "docker");
        let npm = Path::new("/usr/local/lib/node_modules/x/bin/alter-zero");
        assert_eq!(install_method(npm, true), "npm");
    }

    #[test]
    fn the_terminal_is_the_program_that_draws_and_never_its_version() {
        for (vars, want) in [
            (
                &[("TERM_PROGRAM", "ghostty"), ("TERM", "xterm-ghostty")][..],
                "ghostty",
            ),
            (
                &[
                    ("TERM_PROGRAM", "iTerm.app"),
                    ("TERM_PROGRAM_VERSION", "3.5.11"),
                ],
                "iterm2",
            ),
            (&[("TERM_PROGRAM", "Apple_Terminal")], "apple-terminal"),
            (&[("TERM_PROGRAM", "vscode")], "vscode"),
            (&[("TERM_PROGRAM", "WarpTerminal")], "warp"),
            (&[("TERM_PROGRAM", "WezTerm")], "wezterm"),
            (&[("TERM_PROGRAM", "zed")], "zed"),
            (
                &[
                    ("TERMINAL_EMULATOR", "JetBrains-JediTerm"),
                    ("TERM", "xterm-256color"),
                ],
                "jetbrains",
            ),
            (
                &[("WT_SESSION", "b1f2"), ("TERM", "xterm-256color")],
                "windows-terminal",
            ),
            (
                &[("KITTY_WINDOW_ID", "1"), ("TERM", "xterm-kitty")],
                "kitty",
            ),
            (&[("TERM", "alacritty")], "alacritty"),
            (&[("TERM", "foot-extra")], "foot"),
            (
                &[("KONSOLE_VERSION", "240800"), ("TERM", "xterm-256color")],
                "konsole",
            ),
            (
                &[("VTE_VERSION", "7600"), ("TERM", "xterm-256color")],
                "vte",
            ),
            (&[("TERM", "linux")], "linux-console"),
            (&[("TERM", "xterm-256color")], "other"),
            (&[], "other"),
        ] {
            assert_eq!(terminal(env(vars)), want, "{vars:?}");
        }
    }

    #[test]
    fn what_wraps_the_terminal_is_what_draws_it() {
        // The outer terminal's variables reach through a multiplexer and into
        // an editor's own terminal, and may name one no longer attached.
        for (vars, want) in [
            (
                &[
                    ("TMUX", "/tmp/tmux-1000/default,1,0"),
                    ("TERM_PROGRAM", "tmux"),
                    ("KITTY_WINDOW_ID", "1"),
                ][..],
                "tmux",
            ),
            (&[("TERM", "screen-256color"), ("STY", "1.pts")], "screen"),
            (&[("ZELLIJ", "0"), ("TERM_PROGRAM", "ghostty")], "zellij"),
            (&[("TERM", "tmux-256color")], "tmux"),
            (
                &[("NVIM", "/run/nvim.sock"), ("TERM_PROGRAM", "ghostty")],
                "neovim",
            ),
            (&[("INSIDE_EMACS", "29.1,vterm")], "emacs"),
        ] {
            assert_eq!(terminal(env(vars)), want, "{vars:?}");
        }
    }

    #[test]
    fn a_name_no_list_holds_is_other_and_never_the_name() {
        for name in ["my-private-term", "/opt/secret/term", "<b>", ""] {
            assert_eq!(
                terminal(env(&[("TERM_PROGRAM", name)])),
                "other",
                "{name:?}"
            );
        }
    }

    #[test]
    fn where_it_runs_is_a_yes_or_a_no() {
        assert!(is_wsl(env(&[("WSL_DISTRO_NAME", "Ubuntu")]), None));
        assert!(is_wsl(env(&[]), Some("5.15.153.1-microsoft-standard-WSL2")));
        assert!(!is_wsl(env(&[]), Some("6.12.1-arch1-1")));
        assert!(!is_wsl(env(&[("WSL_DISTRO_NAME", "")]), None));

        assert!(is_container(env(&[]), true));
        assert!(is_container(env(&[("container", "podman")]), false));
        assert!(!is_container(env(&[]), false));

        for name in ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"] {
            assert!(is_ssh(env(&[(name, "10.0.0.1 1 10.0.0.2 22")])), "{name}");
        }
        assert!(
            !is_ssh(env(&[("SSH_AUTH_SOCK", "/tmp/agent")])),
            "an agent is not a session"
        );
    }

    #[test]
    fn a_size_is_a_band_that_many_machines_share() {
        for (cores, want) in [
            (1, 1),
            (2, 2),
            (6, 4),
            (8, 8),
            (12, 8),
            (20, 16),
            (256, 256),
        ] {
            assert_eq!(core_band(cores), Some(want), "{cores}");
        }
        assert_eq!(core_band(0), None);
        assert_eq!(core_band(1 << 20), Some(MAX_BAND));

        // What a machine reports is what the firmware left it: 15.5 of 16.
        let gib = |tenths: u64| tenths * (1 << 30) / 10;
        for (bytes, want) in [
            (gib(155), 16),
            (gib(160), 16),
            (gib(75), 8),
            (gib(312), 32),
            (gib(240), 32),
            (gib(180), 16),
            (gib(4), 1),
        ] {
            assert_eq!(memory_band(bytes), Some(want), "{bytes}");
        }
        assert_eq!(memory_band(0), None);
        assert_eq!(memory_band(u64::MAX), Some(MAX_BAND));
    }

    #[test]
    fn the_memory_is_the_total_line_of_meminfo() {
        let meminfo = "MemTotal:       16265432 kB\nMemFree:          812344 kB\n";
        assert_eq!(meminfo_total(meminfo), Some(16_265_432 * 1024));
        for junk in ["", "MemFree: 12 kB\n", "MemTotal: lots kB\n"] {
            assert_eq!(meminfo_total(junk), None, "{junk:?}");
        }
    }
}
