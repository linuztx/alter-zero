//! The `update` subcommand boundary (`docs/distribution/update.md`): `alter-zero update`
//! asks the repository for its newest release and, when it is newer than
//! this binary, runs the platform installer over this binary's directory.
//! Unix fetches install.sh. Windows embeds install.ps1 so that the code
//! replacing the running image always matches the binary calling it.
//! Run by [`super::startup::resolve_cli`] in cooked
//! mode — before the tokio runtime and the terminal, like every other CLI
//! resolution (`docs/cli/cli.md`).
//!
//! The decisions are the pure `update` module's; this file resolves the
//! executable's own path, prints, and hands the installer its variables:
//! `ALTER_ZERO_INSTALL_DIR` (this binary's directory, so the update lands
//! over the binary that asked for it), `ALTER_ZERO_VERSION` (the release
//! just resolved, so the two halves cannot disagree about which version is
//! newest) and `ALTER_ZERO_INSTALL_BASE_URL` (the same repository the check
//! read, so a fork or a stand-in server serves both). The Unix script is fetched
//! here and run from a file rather than piped: a fetch that fails must fail
//! loudly, and `sh` reading an empty pipe exits 0.
//!
//! `ALTER_ZERO_UPDATE_CHECK=0` silences the *automatic* check; an explicit
//! `alter-zero update` is the user's own request and runs regardless.

#[cfg(unix)]
use std::io::Write;
use std::path::Path;
use std::process::Command;

use alter_zero::update;

use super::config;

/// The file this process runs from, with links resolved — the binary the
/// update replaces and whose install method it judges. Linux's
/// `current_exe` already reads through a link; macOS's names the path the
/// program was started by, which through an `az` link in another directory
/// is the link's, and the update would land beside it
/// (`docs/distribution/update.md`). A path that no longer resolves (the
/// binary replaced under a running process) is kept as it was read.
pub(crate) fn running_binary() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let resolved = std::fs::canonicalize(&exe).unwrap_or(exe);
    // PowerShell 5.1's path provider needs ordinary drive and UNC paths.
    #[cfg(windows)]
    if let Some(path) = resolved.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if let Some(share) = path.strip_prefix(r"UNC\") {
            return Ok(format!(r"\\{share}").into());
        }
        if Path::new(path).is_absolute() {
            return Ok(path.into());
        }
    }
    Ok(resolved)
}

/// Run the subcommand and return the process exit code: `0` when this binary
/// is already the newest release or the installer finished, `1` when the
/// check, the fetch or the install could not be done — or when this binary
/// is a `cargo` build directory's, which is a checkout to `git pull`, not an
/// install to overwrite, or a package manager's under `node_modules`, which
/// that manager updates (`docs/distribution/npm.md`). The installer's own output is the
/// progress report.
pub(crate) fn run() -> i32 {
    // The command as it was typed (`az`, `alter-zero`) leads each problem
    // line; a release is named by the package's name.
    let bin = super::startup::bin_name();
    let package = env!("CARGO_PKG_NAME");
    let current = env!("CARGO_PKG_VERSION");
    let exe = match running_binary() {
        Ok(path) => path,
        Err(err) => {
            eprintln!("{bin} update: cannot tell where this binary is: {err}");
            return 1;
        }
    };
    if update::is_cargo_build_dir(&exe) {
        eprintln!(
            "{bin} update: {} is a cargo build directory, not an install — update the checkout instead:\n  git pull && cargo build --release",
            exe.display()
        );
        return 1;
    }
    if let Some(manager) = update::package_manager(&exe) {
        let name = manager.name();
        eprintln!(
            "{bin} update: {name} installed {} — update it with {name} instead:\n  {}",
            exe.display(),
            update::update_command(&bin, Some(manager))
        );
        return 1;
    }
    let Some(dir) = exe.parent() else {
        eprintln!("{bin} update: {} has no parent directory", exe.display());
        return 1;
    };
    #[cfg(windows)]
    let Some(name) = exe.file_name().filter(|name| {
        name.eq_ignore_ascii_case("alter-zero.exe") || name.eq_ignore_ascii_case("az.exe")
    }) else {
        eprintln!(
            "{bin} update: unexpected executable name — restore the name alter-zero.exe first"
        );
        return 1;
    };
    let repo = config::update_repo_url();
    println!("Checking {repo} for a newer release…");
    let latest = match update::fetch_latest(&repo, current) {
        Ok(latest) => latest,
        Err(err) => {
            eprintln!("{bin} update: could not check for a release: {err}");
            return 1;
        }
    };
    if !update::is_newer(current, &latest) {
        println!("{package} {current} is the newest release.");
        return 0;
    }
    println!(
        "{package} v{latest} is out — this is v{current}. Installing it over {}.",
        dir.display()
    );
    #[cfg(unix)]
    return install(&bin, dir, &repo, &latest);
    #[cfg(windows)]
    install(dir, name, &repo, &latest).unwrap_or_else(|err| {
        eprintln!("{bin} update: cannot install in {}: {err}", dir.display());
        1
    })
}

#[cfg(unix)]
fn install(bin: &str, dir: &Path, repo: &str, latest: &str) -> i32 {
    let script = match update::fetch_installer(repo, env!("CARGO_PKG_VERSION")) {
        Ok(script) => script,
        Err(err) => {
            eprintln!("{bin} update: could not fetch the installer: {err}");
            return 1;
        }
    };
    let mut file = match tempfile::Builder::new()
        .prefix("alter-zero-install-")
        .suffix(".sh")
        .tempfile()
    {
        Ok(file) => file,
        Err(err) => {
            eprintln!("{bin} update: could not write the installer to a temp file: {err}");
            return 1;
        }
    };
    if let Err(err) = file
        .write_all(script.as_bytes())
        .and_then(|()| file.flush())
    {
        eprintln!("{bin} update: could not write the installer to a temp file: {err}");
        return 1;
    }
    let status = Command::new("sh")
        .arg(file.path())
        .env("ALTER_ZERO_INSTALL_DIR", dir)
        .env("ALTER_ZERO_VERSION", format!("v{latest}"))
        .env("ALTER_ZERO_INSTALL_BASE_URL", repo)
        .status();
    match status {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("{bin} update: could not run sh: {err}");
            1
        }
    }
}

/// Keep the mapped image under a unique name until this command exits.
/// The installer reports completion synchronously, including any failure
/// to replace the executable or its hard link.
#[cfg(windows)]
fn install(dir: &Path, name: &std::ffi::OsStr, repo: &str, latest: &str) -> std::io::Result<i32> {
    use std::io;

    let mut files = tempfile::Builder::new();
    files.prefix(".alter-zero-").suffix(".bak");
    let backup = files.tempfile_in(dir)?;
    let mut path = backup.path().to_owned();
    backup.close()?;
    const INSTALLER: &str = concat!(
        "try {\n",
        include_str!("../../install.ps1"),
        "\n} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"
    );
    let mut child = alter_zero::subprocess::spawn_shell_with(None, INSTALLER, |cmd| {
        // Let inbox PowerShell find its own Get-FileHash. Inheriting
        // PowerShell 7's module path can load an incompatible Utility module.
        cmd.env_remove("PSModulePath")
            .env("ALTER_ZERO_UPDATE_BACKUP", &path)
            .env("ALTER_ZERO_UPDATE_NAME", name)
            .env("ALTER_ZERO_VERSION", format!("v{latest}"))
            .env("ALTER_ZERO_INSTALL_BASE_URL", repo);
    })?;

    // The job runs without a console, so inherited console handles lose
    // messages. Forward both pipes concurrently, even on a real terminal.
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    std::thread::scope(|scope| {
        scope.spawn(move || io::copy(&mut stderr, &mut io::stderr()));
        let _ = io::copy(&mut stdout, &mut io::stdout());
    });
    let status = child.wait()?;
    if status.success() {
        // A closing shell (e.g. SSH) may terminate the cleanup helper.
        // Move the old image out of the installation first where possible.
        // Across volumes, keep the same-directory backup for cleanup.
        if let Ok(file) = files.tempfile() {
            let mut temp = file.into_temp_path();
            if std::fs::rename(&path, &temp).is_ok() {
                temp.disable_cleanup(true);
                path = temp.to_path_buf();
            }
        }
        remove_after_exit(&path);
    }
    Ok(status.code().unwrap_or(1))
}

/// Only the cleanup can outlive the updater. Never pass a path as shell
/// source or keep the caller's output pipes open.
#[cfg(windows)]
fn remove_after_exit(backup: &Path) {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let shell = alter_zero::subprocess::tool_shell();
    let result = Command::new(shell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Wait-Process -Id $env:ALTER_ZERO_UPDATE_PID -ErrorAction SilentlyContinue; \
             [IO.File]::Delete($env:ALTER_ZERO_UPDATE_BACKUP)",
        ])
        .env_remove("PSModulePath")
        .env("ALTER_ZERO_UPDATE_PID", std::process::id().to_string())
        .env("ALTER_ZERO_UPDATE_BACKUP", backup)
        // Do not keep the caller's directory open after returning to the shell.
        .current_dir(shell.parent().expect("absolute PowerShell path"))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(err) = result {
        eprintln!(
            "Remove {} after closing Alter Zero: {err}",
            backup.display()
        );
    }
}
