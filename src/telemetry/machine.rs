//! What a ping says of the machine beside its platform
//! (`docs/distribution/telemetry.md` *The machine*): which terminal it runs
//! in, how the app was installed, roughly how big the machine is, and whether
//! it is WSL, a container or the far end of an ssh connection.
//!
//! **Nothing here goes out as the machine wrote it.** A name is one of the
//! names in this file or [`OTHER`], so a terminal only its author runs isn't
//! sent by its name, and a size is rounded to a power of two before it is
//! stored ([`Machine::new`]), so none is exact enough to single a machine out.
//!
//! Pure like the rest of [`super`]: the boundary (`tui::telemetry`) passes
//! the environment, the terminal's own answer and what it read from files.

use std::path::Path;

use serde::Serialize;

use crate::update::{self, PackageManager};

/// A terminal or an install this file has no name for.
pub const OTHER: &str = "other";

/// The most cores a ping says; the collector takes no more.
const MAX_CPUS: u32 = 256;

/// The most memory a ping says, in gigabytes; the collector takes no more.
const MAX_MEMORY_GB: u32 = 1024;

/// The facts a ping carries beside [`super::Platform`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Machine {
    /// The terminal the app is drawn by ([`terminal_name`]).
    pub terminal: &'static str,
    /// How the app got here ([`install_method`]).
    pub install: &'static str,
    /// The cores it may use, as a power of two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpus: Option<u32>,
    /// The memory in gigabytes, as a power of two. Absent where the system
    /// gives it in no file and no command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_gb: Option<u32>,
    /// What it runs inside ([`runs_in`]). Absent for an ordinary machine.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runs_in: Vec<&'static str>,
}

impl Machine {
    /// The facts as the wire carries them: `cpus` cores and `memory` bytes,
    /// both rounded here so that no caller can pass on an exact one.
    #[must_use]
    pub fn new(
        terminal: &'static str,
        install: &'static str,
        cpus: Option<usize>,
        memory: Option<u64>,
        runs_in: Vec<&'static str>,
    ) -> Self {
        let cpus = cpus.and_then(|cores| u64::try_from(cores).ok());
        // Rounded in megabytes: what the system keeps for itself leaves a
        // 16 GB machine 15 and a half.
        let megabytes = memory.map(|bytes| bytes >> 20);
        Self {
            terminal,
            install,
            cpus: cpus.and_then(|cores| rounded(cores, MAX_CPUS)),
            memory_gb: megabytes
                .and_then(|size| rounded(size, MAX_MEMORY_GB << 10))
                .map(|size| (size >> 10).max(1)),
            runs_in,
        }
    }
}

/// The power of two nearest to `size`, the lower one halfway between two, and
/// no more than `most`, itself one. `None` for a size of nothing.
fn rounded(size: u64, most: u32) -> Option<u32> {
    let size = u32::try_from(size).unwrap_or(most).min(most);
    let lower = 1 << size.checked_ilog2()?;
    Some(if size - lower > lower / 2 {
        lower * 2
    } else {
        lower
    })
}

/// The terminals a ping can name, by what each calls itself in `TERM`, in
/// `TERM_PROGRAM` or when it is asked ([`crate::links::plain_name`]).
const TERMINALS: [(&str, &str); 26] = [
    ("alacritty", "alacritty"),
    ("appleterminal", "apple-terminal"),
    ("contour", "contour"),
    ("foot", "foot"),
    ("ghostty", "ghostty"),
    ("herdr", "herdr"),
    ("hyper", "hyper"),
    ("iterm2", "iterm2"),
    ("itermapp", "iterm2"),
    ("kitty", "kitty"),
    ("konsole", "konsole"),
    ("linux", "linux-console"),
    ("mintty", "mintty"),
    ("rio", "rio"),
    ("rxvt", "rxvt"),
    ("screen", "screen"),
    ("st", "st"),
    ("tabby", "tabby"),
    ("tmux", "tmux"),
    ("vscode", "vscode"),
    ("warpterminal", "warp"),
    ("waveterm", "wave"),
    ("wezterm", "wezterm"),
    ("xterm", "xterm"),
    ("zed", "zed"),
    ("zellij", "zellij"),
];

/// The variables set by a program that is a terminal to what runs in it, and
/// that was itself started from one: an editor's own terminal, a multiplexer,
/// a herdr-core terminal. They outrank everything left over from the outer
/// terminal, which such a program passes on.
const HOSTS: [(&str, &str); 8] = [
    ("NVIM", "neovim"),
    ("VIM_TERMINAL", "vim"),
    ("INSIDE_EMACS", "emacs"),
    ("TERMINAL_EMULATOR", "jetbrains"),
    ("TMUX", "tmux"),
    ("STY", "screen"),
    ("ZELLIJ", "zellij"),
    (crate::herdr::TERMINAL_ID_ENV, "herdr"),
];

/// The variables of the terminals that may say their name nowhere else. VTE
/// is the library behind most of GNOME's, so it is the last to be asked for.
const OWN_VARS: [(&str, &str); 11] = [
    ("KITTY_WINDOW_ID", "kitty"),
    ("GHOSTTY_RESOURCES_DIR", "ghostty"),
    ("WEZTERM_PANE", "wezterm"),
    ("ITERM_SESSION_ID", "iterm2"),
    ("ALACRITTY_WINDOW_ID", "alacritty"),
    ("WT_SESSION", "windows-terminal"),
    ("KONSOLE_VERSION", "konsole"),
    ("GNOME_TERMINAL_SCREEN", "gnome-terminal"),
    ("PTYXIS_VERSION", "ptyxis"),
    ("XTERM_VERSION", "xterm"),
    ("VTE_VERSION", "vte"),
];

/// Which of [`TERMINALS`] calls itself `name`.
fn known(name: &str) -> Option<&'static str> {
    let name = crate::links::plain_name(name);
    TERMINALS
        .into_iter()
        .find_map(|(own, terminal)| (own == name).then_some(terminal))
}

/// The terminal the app is drawn by, from the environment and from what the
/// terminal answered when the startup read asked its name
/// (`InlineViewport::terminal_name`, `None` where nobody asked).
///
/// The nearest one wins. A terminal started from another inherits its
/// variables, so they are believed in the order of how hard they are to
/// inherit: a multiplexer's `TERM`, which it sets over any other; the
/// variables of `HOSTS`; the terminal's own answer; a `TERM` only one
/// terminal uses; `TERM_PROGRAM`, where a name this file lacks settles it as
/// [`OTHER`]; and last `OWN_VARS`.
#[must_use]
pub fn terminal_name(var: impl Fn(&str) -> Option<String>, answered: Option<&str>) -> &'static str {
    let var = |name: &str| var(name).filter(|value| !value.is_empty());
    let set_by = |names: &[(&str, &'static str)]| {
        names
            .iter()
            .find_map(|(name, terminal)| var(name).map(|_| *terminal))
    };
    // `xterm-256color` is what nearly every terminal says.
    let term = var("TERM").and_then(|term| {
        term.split(['-', '.'])
            .filter(|word| *word != "xterm")
            .find_map(known)
    });
    if let Some(multiplexer @ ("tmux" | "screen")) = term {
        // tmux goes by `screen` too, and its session says which it is.
        return var("TMUX").map_or(multiplexer, |_| "tmux");
    }
    let answer = answered.and_then(|answer| answer.split(['(', ' ']).next());
    set_by(&HOSTS)
        .or_else(|| answer.and_then(known))
        .or(term)
        .or_else(|| var("TERM_PROGRAM").map(|name| known(&name).unwrap_or(OTHER)))
        .or_else(|| set_by(&OWN_VARS))
        .or_else(|| (answer == Some("VTE")).then_some("vte"))
        .unwrap_or(OTHER)
}

/// How the app was installed, by where its binary is: a package manager's
/// `node_modules`, cargo's own folders, where `install.sh` and `install.ps1`
/// put it, or where the AUR packages and the Docker image do. The last two
/// share a folder with anything installed by hand, so each is known by what
/// comes with it, which `exists` looks for.
#[must_use]
pub fn install_method(exe: &Path, exists: impl Fn(&str) -> bool) -> &'static str {
    if let Some(manager) = update::package_manager(exe) {
        return match manager {
            PackageManager::Npm => "npm",
            PackageManager::Pnpm => "pnpm",
            PackageManager::Yarn => "yarn",
            PackageManager::Bun => "bun",
        };
    }
    if update::is_cargo_build_dir(exe) {
        return "source";
    }
    let Some(dir) = exe.parent() else {
        return OTHER;
    };
    if dir.ends_with(".cargo/bin") {
        "cargo"
    } else if dir.ends_with(".local/bin") || dir.ends_with("AlterZero/bin") {
        "script"
    } else if dir == Path::new("/usr/bin")
        && [
            "/usr/share/licenses/alter-zero",
            "/usr/share/licenses/alter-zero-bin",
        ]
        .into_iter()
        .any(&exists)
    {
        "aur"
    } else if dir == Path::new("/usr/local/bin") && exists("/run/alter-zero") {
        "docker"
    } else {
        OTHER
    }
}

/// The memory a Linux machine has in all, in bytes, from the contents of its
/// `/proc/meminfo`.
#[must_use]
pub fn memory_from_meminfo(contents: &str) -> Option<u64> {
    let total = contents
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let kilobytes: u64 = total.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kilobytes.checked_mul(1024)
}

/// Which of a container, ssh and WSL the app runs inside, in that order:
/// what explains a clipboard, a browser or a sandbox that isn't there.
/// `kernel` is what Linux calls its release, where Microsoft's names its
/// maker.
#[must_use]
pub fn runs_in(
    var: impl Fn(&str) -> Option<String>,
    exists: impl Fn(&str) -> bool,
    kernel: &str,
    over_ssh: bool,
) -> Vec<&'static str> {
    let var = |name: &str| var(name).filter(|value| !value.is_empty());
    let wsl = var("WSL_DISTRO_NAME").is_some() || kernel.to_ascii_lowercase().contains("microsoft");
    // systemd counts WSL among the containers, by its own name.
    let container = ["/.dockerenv", "/run/.containerenv"]
        .into_iter()
        .any(exists)
        || var("KUBERNETES_SERVICE_HOST").is_some()
        || var("container").is_some_and(|kind| kind != "wsl");
    [(container, "container"), (over_ssh, "ssh"), (wsl, "wsl")]
        .into_iter()
        .filter_map(|(inside, name)| inside.then_some(name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The terminal named from these variables and this answer, held to the
    /// shape the collector takes (`telemetry/src/lib.js`).
    fn terminal(vars: &[(&str, &str)], answered: Option<&str>) -> &'static str {
        let name = terminal_name(
            |name| {
                vars.iter()
                    .find(|(set, _)| *set == name)
                    .map(|(_, value)| (*value).to_string())
            },
            answered,
        );
        assert_fits_the_wire(name);
        name
    }

    fn assert_fits_the_wire(name: &str) {
        let fits = (1..=24).contains(&name.len())
            && !name.starts_with('-')
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        assert!(fits, "the collector refuses {name:?}");
    }

    const X: (&str, &str) = ("TERM", "xterm-256color");

    #[test]
    fn a_terminal_is_known_by_its_own_term_value() {
        for (term, want) in [
            ("xterm-kitty", "kitty"),
            ("xterm-ghostty", "ghostty"),
            ("wezterm", "wezterm"),
            ("alacritty", "alacritty"),
            ("alacritty-direct", "alacritty"),
            ("foot-extra", "foot"),
            ("st-256color", "st"),
            ("rxvt-unicode-256color", "rxvt"),
            ("linux", "linux-console"),
        ] {
            assert_eq!(terminal(&[("TERM", term)], None), want, "{term}");
        }
    }

    #[test]
    fn a_terminal_is_known_by_the_name_it_gives_its_programs() {
        for (program, want) in [
            ("iTerm.app", "iterm2"),
            ("Apple_Terminal", "apple-terminal"),
            ("vscode", "vscode"),
            ("WezTerm", "wezterm"),
            ("ghostty", "ghostty"),
            ("WarpTerminal", "warp"),
            ("zed", "zed"),
            ("Hyper", "hyper"),
            ("Tabby", "tabby"),
            ("waveterm", "wave"),
            ("rio", "rio"),
            ("mintty", "mintty"),
            ("herdr", "herdr"),
        ] {
            assert_eq!(terminal(&[X, ("TERM_PROGRAM", program)], None), want);
        }
    }

    #[test]
    fn a_terminal_that_says_neither_is_known_by_the_variables_it_sets() {
        for (name, want) in [
            ("KITTY_WINDOW_ID", "kitty"),
            ("WEZTERM_PANE", "wezterm"),
            ("ITERM_SESSION_ID", "iterm2"),
            ("ALACRITTY_WINDOW_ID", "alacritty"),
            ("WT_SESSION", "windows-terminal"),
            ("KONSOLE_VERSION", "konsole"),
            ("GNOME_TERMINAL_SCREEN", "gnome-terminal"),
            ("PTYXIS_VERSION", "ptyxis"),
            ("VTE_VERSION", "vte"),
            ("XTERM_VERSION", "xterm"),
        ] {
            assert_eq!(terminal(&[X, (name, "1")], None), want, "{name}");
        }
        // VTE is a library, and the terminal made of it is the better name.
        let gnome = [X, ("VTE_VERSION", "7600"), ("GNOME_TERMINAL_SCREEN", "/a")];
        assert_eq!(terminal(&gnome, None), "gnome-terminal");
        assert_eq!(terminal(&gnome, Some("VTE(7600)")), "gnome-terminal");
        // Windows sets no TERM at all.
        assert_eq!(terminal(&[("WT_SESSION", "1")], None), "windows-terminal");
    }

    #[test]
    fn the_innermost_terminal_is_the_one_that_is_named() {
        let kitty = ("KITTY_WINDOW_ID", "1");
        for (vars, want) in [
            // A multiplexer over whatever it was started from.
            (vec![("TERM", "tmux-256color"), kitty], "tmux"),
            (
                vec![("TERM", "screen-256color"), ("TMUX", "/t,1,0")],
                "tmux",
            ),
            (
                vec![("TERM", "screen.xterm-256color"), ("STY", "1.a")],
                "screen",
            ),
            (
                vec![X, ("TMUX", "/t,1,0"), ("TERM_PROGRAM", "tmux")],
                "tmux",
            ),
            (vec![("TERM", "xterm-kitty"), ("ZELLIJ", "0")], "zellij"),
            // An editor's own terminal, in a multiplexer or not.
            (vec![X, ("NVIM", "/run/n"), ("TMUX", "/t,1,0")], "neovim"),
            (vec![X, ("VIM_TERMINAL", "901"), kitty], "vim"),
            (vec![X, ("INSIDE_EMACS", "29.1,vterm")], "emacs"),
            (vec![X, ("HC_TERMINAL_ID", "t1"), kitty], "herdr"),
            (
                vec![X, ("TERMINAL_EMULATOR", "JetBrains-JediTerm")],
                "jetbrains",
            ),
            // …and a multiplexer inside an editor's, by what it makes of TERM.
            (vec![("TERM", "tmux-256color"), ("NVIM", "/run/n")], "tmux"),
            // A terminal started from another: VS Code's from kitty, and
            // Alacritty from VS Code's.
            (vec![X, ("TERM_PROGRAM", "vscode"), kitty], "vscode"),
            (
                vec![("TERM", "alacritty"), ("TERM_PROGRAM", "vscode")],
                "alacritty",
            ),
        ] {
            assert_eq!(terminal(&vars, None), want, "{vars:?}");
        }
    }

    #[test]
    fn a_terminal_that_answered_is_named_by_its_answer() {
        // Over ssh nothing else of it arrives.
        for (answer, want) in [
            ("WezTerm 20240203-110809-5046fc22", "wezterm"),
            ("iTerm2 3.5.11", "iterm2"),
            ("kitty(0.36.4)", "kitty"),
            ("ghostty 1.1.0", "ghostty"),
            ("foot(1.20.2)", "foot"),
            ("XTerm(390)", "xterm"),
            ("Konsole 24.02.0", "konsole"),
            ("contour 0.4.3", "contour"),
            ("VTE(7600)", "vte"),
        ] {
            assert_eq!(terminal(&[X], Some(answer)), want, "{answer}");
        }
        // An answer that names a library leaves it to what the program around
        // it said of itself.
        for (answer, program, want) in [
            ("libghostty", "herdr", "herdr"),
            ("xterm.js(5.6.0)", "vscode", "vscode"),
        ] {
            let vars = [X, ("TERM_PROGRAM", program)];
            assert_eq!(terminal(&vars, Some(answer)), want, "{answer}");
        }
    }

    #[test]
    fn every_host_the_rest_of_the_app_knows_is_one_a_ping_can_name() {
        let known = crate::images::MULTIPLEXER_SESSION_VARS
            .into_iter()
            .chain(crate::links::EDITOR_TERMINAL_VARS);
        for name in known {
            assert!(HOSTS.iter().any(|(host, _)| *host == name), "{name}");
        }
    }

    #[test]
    fn a_terminal_this_list_lacks_is_never_sent_by_its_name() {
        assert_eq!(terminal(&[], None), OTHER);
        assert_eq!(terminal(&[("TERM", "")], None), OTHER);
        assert_eq!(terminal(&[X], None), OTHER, "every terminal says xterm");
        assert_eq!(terminal(&[("TERM", "xterm")], None), OTHER);
        assert_eq!(terminal(&[X], Some("JanesOwnTerm 0.1")), OTHER);
        // One that does name itself isn't taken for the terminal around it.
        let janes = [X, ("TERM_PROGRAM", "janes-term"), ("KITTY_WINDOW_ID", "1")];
        assert_eq!(terminal(&janes, None), OTHER);
    }

    #[test]
    fn an_install_is_known_by_where_the_binary_is() {
        let none = |_: &str| false;
        for (exe, want) in [
            (
                "/usr/lib/node_modules/@linuztx/alter-zero/node_modules/@linuztx/alter-zero-linux-x64/bin/alter-zero",
                "npm",
            ),
            (
                "/home/me/.local/share/pnpm/global/5/.pnpm/@linuztx+alter-zero@1/node_modules/@linuztx/alter-zero/bin/alter-zero",
                "pnpm",
            ),
            ("/home/me/alter-zero/target/release/alter-zero", "source"),
            ("/home/me/.cargo/bin/alter-zero", "cargo"),
            ("/home/me/.local/bin/alter-zero", "script"),
            (
                "/home/me/AppData/Local/AlterZero/bin/alter-zero.exe",
                "script",
            ),
            ("/home/me/Downloads/alter-zero", OTHER),
            ("/usr/bin/alter-zero", OTHER),
            ("/usr/local/bin/alter-zero", OTHER),
            ("", OTHER),
        ] {
            let method = install_method(Path::new(exe), none);
            assert_fits_the_wire(method);
            assert_eq!(method, want, "{exe}");
        }
    }

    #[test]
    fn a_package_or_an_image_is_known_by_what_came_with_the_binary() {
        for (exe, beside, want) in [
            (
                "/usr/bin/alter-zero",
                "/usr/share/licenses/alter-zero",
                "aur",
            ),
            (
                "/usr/bin/alter-zero",
                "/usr/share/licenses/alter-zero-bin",
                "aur",
            ),
            ("/usr/local/bin/alter-zero", "/run/alter-zero", "docker"),
            // The script, run inside this project's own image.
            ("/root/.local/bin/alter-zero", "/run/alter-zero", "script"),
        ] {
            assert_eq!(install_method(Path::new(exe), |path| path == beside), want);
        }
    }

    #[test]
    fn each_install_still_brings_what_it_is_known_by() {
        let brings = |file: &str, marker: &str| {
            let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file));
            assert!(text.unwrap().contains(marker), "{file}: {marker}");
        };
        for package in ["alter-zero", "alter-zero-bin"] {
            let build = format!("aur/{package}/PKGBUILD");
            brings(&build, "$pkgdir/usr/share/licenses/$pkgname/");
        }
        brings("docker/Dockerfile", "mkdir -m 0700 /run/alter-zero");
        brings("docker/Dockerfile", "/usr/local/bin/alter-zero");
        brings("install.sh", "$HOME/.local/bin");
        brings("install.ps1", r"$env:LOCALAPPDATA 'AlterZero\bin'");
    }

    #[test]
    fn a_size_is_rounded_to_a_power_of_two_before_it_is_kept() {
        let machine = |cpus, memory| Machine::new("kitty", "npm", cpus, memory, Vec::new());
        for (cores, want) in [
            (1, 1),
            (2, 2),
            (3, 2),
            (6, 4),
            (7, 8),
            (8, 8),
            (10, 8),
            (12, 8),
            (14, 16),
            (20, 16),
            (64, 64),
            (192, 128),
            (4096, 256),
        ] {
            assert_eq!(machine(Some(cores), None).cpus, Some(want), "{cores} cores");
        }
        const MIB: u64 = 1024 * 1024;
        for (mib, want) in [
            (480, 1),
            (1_970, 2),
            (3_900, 4),
            (7_800, 8),
            (15_900, 16),
            (18_400, 16),
            (31_800, 32),
            (64_200, 64),
            (9_000_000, 1024),
        ] {
            assert_eq!(
                machine(None, Some(mib * MIB)).memory_gb,
                Some(want),
                "{mib} MiB"
            );
        }
        assert_eq!(machine(None, None).cpus, None);
        assert_eq!(machine(None, None).memory_gb, None);
        // A system that answers nothing useful says nothing.
        assert_eq!(machine(Some(0), Some(0)).cpus, None);
        assert_eq!(machine(Some(0), Some(0)).memory_gb, None);
    }

    #[test]
    fn linux_memory_is_the_total_its_kernel_gives() {
        let text = "MemTotal:       16308408 kB\nMemFree:          814240 kB\nMemAvailable:   11308408 kB\n";
        assert_eq!(memory_from_meminfo(text), Some(16_308_408 * 1024));
        for other in ["", "MemFree: 12 kB\n", "MemTotal: lots kB\n", "MemTotal:\n"] {
            assert_eq!(memory_from_meminfo(other), None, "{other:?}");
        }
    }

    #[test]
    fn what_the_app_runs_inside_is_named() {
        let inside = |vars: &[(&str, &str)], files: &[&str], kernel: &str, ssh: bool| {
            let names = runs_in(
                |name| {
                    vars.iter()
                        .find(|(set, _)| *set == name)
                        .map(|(_, value)| (*value).to_string())
                },
                |path| files.contains(&path),
                kernel,
                ssh,
            );
            names.iter().for_each(|name| assert_fits_the_wire(name));
            names
        };
        let wsl = "5.15.153.1-microsoft-standard-WSL2\n";
        let plain = "6.18.44-arch1-1\n";
        assert!(inside(&[], &[], plain, false).is_empty());
        assert_eq!(inside(&[], &["/.dockerenv"], plain, false), ["container"]);
        assert_eq!(
            inside(&[], &["/run/.containerenv"], plain, false),
            ["container"]
        );
        for (name, value) in [
            ("container", "lxc"),
            ("KUBERNETES_SERVICE_HOST", "10.0.0.1"),
        ] {
            assert_eq!(inside(&[(name, value)], &[], plain, false), ["container"]);
        }
        assert_eq!(inside(&[], &[], plain, true), ["ssh"]);
        assert_eq!(inside(&[], &[], wsl, false), ["wsl"]);
        assert_eq!(
            inside(&[("WSL_DISTRO_NAME", "Ubuntu")], &[], "", false),
            ["wsl"]
        );
        // systemd counts WSL among the containers, by its own name.
        assert_eq!(inside(&[("container", "wsl")], &[], wsl, false), ["wsl"]);
        // All three at once, each once, in the order of their names.
        assert_eq!(
            inside(&[("container", "podman")], &["/.dockerenv"], wsl, true),
            ["container", "ssh", "wsl"]
        );
        // Set but empty says nothing.
        assert!(inside(&[("container", "")], &[], plain, false).is_empty());
    }
}
