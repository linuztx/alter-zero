//! The build script: the built-ins' hashes and the idle text layout.
//!
//! **The hashes** (`docs/extensions/builtin-updates.md`): the length and
//! SHA-256 of every file under `prompts/skills` and `prompts/agents`, the
//! folders the built-in skills and agent types are embedded from, in a table
//! `src/builtins.rs` includes, so a launch's sync never hashes the binary's
//! own copies (`docs/performance/startup.md`). Every build writes it.
//!
//! **The layout** (`docs/performance/text-layout.md`): one linker script,
//! asked for on the `alter-zero` binary's link. The script gathers the
//! functions an idle session runs (`layout/idle-functions.txt`) into a
//! section of their own, so the code a session keeps in memory is the code
//! it runs: a third less resident memory at rest, and a figure that stops
//! moving by a megabyte whenever an unrelated change shifts the default
//! order.
//!
//! The layout applies to the builds people run — `release` and `dist`, on a Linux
//! target, where GNU ld or lld reads the script — and stands aside
//! otherwise. A `dev` build is linked as it always was (the script costs a
//! second or two per link there, for a binary nobody leaves idling);
//! another OS has another object format; a `-fuse-ld=` naming a linker that
//! takes no such script (gold, mold) is noticed in the flags and skipped
//! with a warning rather than left to fail the link.
//! `ALTER_ZERO_TEXT_LAYOUT=0` turns it off for any build and `=1` on for a
//! `dev` one. The binary runs the same either way; only where its functions
//! sit differs.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "layout/script.rs"]
mod script;

/// The list, relative to the package root (a build script's cwd).
const LIST: &str = "layout/idle-functions.txt";

/// The variable that turns the layout off for a build.
const SWITCH: &str = "ALTER_ZERO_TEXT_LAYOUT";

/// The built-ins' folders, relative to the package root.
const BUILTIN_DIRS: [&str; 2] = ["prompts/skills", "prompts/agents"];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // Before the layout's early returns: every build needs the table.
    builtin_hashes();
    println!("cargo::rerun-if-changed=layout/script.rs");
    println!("cargo::rerun-if-changed={LIST}");
    println!("cargo::rerun-if-env-changed={SWITCH}");
    if let Some(why) = stand_aside() {
        if !why.is_empty() {
            println!("cargo::warning=the idle text layout is off for this build: {why}");
        }
        return;
    }
    let list = fs::read_to_string(LIST).unwrap_or_else(|err| panic!("{LIST}: {err}"));
    let groups = script::groups(&list).unwrap_or_else(|err| panic!("{LIST}: {err}"));
    if groups.iter().all(|group| group.patterns.is_empty()) {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let path = out.join("idle-text.ld");
    fs::write(&path, script::linker_script(&groups))
        .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    // `-T {script}`, two arguments so no path can be mis-split: the form
    // gcc and clang take as drivers and ld takes directly. On the binary
    // only — tests and examples are not what idles in a terminal.
    println!("cargo::rustc-link-arg-bins=-T");
    println!("cargo::rustc-link-arg-bins={}", path.display());
    // What `tests/text_layout.rs` reads to know the binary was laid out.
    println!("cargo::rustc-env=ALTER_ZERO_TEXT_LAYOUT_ACTIVE=1");
}

/// Write `builtin_hashes.rs`: `(repository path, length, SHA-256)` for every
/// file under [`BUILTIN_DIRS`], sorted by path — the table
/// `builtins::built_hash` searches.
fn builtin_hashes() {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let mut files = Vec::new();
    for dir in BUILTIN_DIRS {
        println!("cargo::rerun-if-changed={dir}");
        collect(Path::new(dir), &mut files);
    }
    let mut rows: Vec<(String, usize, String)> = files
        .iter()
        .map(|path| {
            let bytes = fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            // The repository path with `/` on every OS: the shipped
            // history's key (`BuiltinKind::history_key`).
            let key = path
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let hash = Sha256::digest(&bytes)
                .iter()
                .fold(String::new(), |mut hex, byte| {
                    let _ = write!(hex, "{byte:02x}");
                    hex
                });
            (key, bytes.len(), hash)
        })
        .collect();
    rows.sort();
    let mut table = String::from("&[\n");
    for (key, len, hash) in rows {
        let _ = writeln!(table, "    ({key:?}, {len}, {hash:?}),");
    }
    table.push_str("]\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let path = out.join("builtin_hashes.rs");
    fs::write(&path, table).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
}

/// Every file under `dir`, at any depth.
fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
            .path();
        if path.is_dir() {
            collect(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// Why this build is not laid out, when it is not: `Some("")` for a reason
/// that needs no saying (another OS, a `dev` build, the switch), `Some(why)`
/// for one worth a warning, `None` to go ahead.
fn stand_aside() -> Option<String> {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return Some(String::new());
    }
    let switch = env::var(SWITCH)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match switch.as_str() {
        "0" | "false" | "off" | "no" => return Some(String::new()),
        "1" | "true" | "on" | "yes" => {}
        // Unset (or anything else): the builds that are run, not the ones
        // that are tested. `PROFILE` is `release` for the release profile
        // and every profile inheriting it (`dist`), `debug` otherwise.
        _ if env::var("PROFILE").as_deref() != Ok("release") => return Some(String::new()),
        _ => {}
    }
    // gold and mold cannot read the script; when the flags name one, say so
    // and link as before rather than fail.
    let flags = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    if let Some(linker) = script::unsupported_linker(&flags) {
        return Some(format!(
            "the flags select {linker}, which cannot read the linker script ({SWITCH}=0 says the same without this warning)"
        ));
    }
    None
}
