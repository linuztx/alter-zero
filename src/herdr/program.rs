//! alter-zero's entry in the Herdr app's program table
//! (`docs/cli/herdr.md` *The agent's name and icon in the Herdr app*).
//!
//! The Herdr desktop app shows every agent under a **program**: a name and
//! an icon from one table, looked up by the OSC 7501 `app` the agent
//! reports. No escape can carry a name or an icon, and Herdr ships no entry
//! for alter-zero, so it showed as `alter-zero` with the generic agent
//! icon. The person's own `programs.json`, in Herdr's folder, adds entries
//! to the table and Herdr reads it live, so a session in a herdr-core
//! terminal adds alter-zero's entry there, with the Crest icon (an SVG) beside it,
//! once, on a thread of its own.
//!
//! This is the pure half: where Herdr's folder is ([`app_dir`]), the entry
//! ([`entry`]), the file with the entry added ([`with_entry`]) and whether
//! the icon needs writing ([`icon_needs_write`]). An entry the person wrote
//! is theirs, and a file Herdr cannot read is left for them to fix. The
//! writes are the boundary's (`src/tui/herdr.rs`).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The entry's key: the `app` every report carries ([`crate::herdr::AGENT`]),
/// which Herdr looks the program up by.
pub const KEY: &str = crate::herdr::AGENT;

/// The icon's path in Herdr's folder, beside the icons Herdr ships.
pub const ICON: &str = "icons/alter-zero.svg";

/// The icon: the Crest mascot traced as an SVG (`assets/crest.svg`), the
/// banner's wash on a transparent canvas — the tile under it is its ground.
pub const ICON_SVG: &[u8] = include_bytes!("../../assets/crest.svg");

/// Herdr's folder: `HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/herdr-app`,
/// else `~/.config/herdr-app` — Herdr's own `app_dir`, on every platform.
/// An empty variable counts as unset. `None` with neither a variable nor a
/// home.
#[must_use]
pub fn app_dir(var: impl Fn(&str) -> Option<String>, home: Option<&Path>) -> Option<PathBuf> {
    let set = |key: &str| {
        var(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = set("HERDR_APP_HOME") {
        return Some(dir);
    }
    let config = set("XDG_CONFIG_HOME").or_else(|| home.map(|home| home.join(".config")))?;
    Some(config.join("herdr-app"))
}

/// alter-zero's entry: its name, the icon drawn as a picture (`tint`
/// false) on the tile Herdr gives its own agents, how Herdr's menu starts
/// it, and `az`, the short name, as another process name for it.
#[must_use]
pub fn entry() -> Value {
    json!({
        "name": "Alter Zero",
        "icon": ICON,
        "tint": false,
        "tile": "#1c1d21",
        "color": "#ffffff",
        "run": ["alter-zero"],
        "match": ["az"],
    })
}

/// What to do with `programs.json`.
#[derive(Debug, PartialEq, Eq)]
pub enum Programs {
    /// Nothing: the entry is there, or the file is not Herdr's to read.
    Keep,
    /// Write this text in its place.
    Write(String),
}

/// `programs.json` with alter-zero's entry added, from the file's text
/// (`None` or blank when there is none): appended to `programs`, every key
/// already there kept in its order. [`Programs::Keep`] when the file has an
/// entry for alter-zero already — in any case of its key, as Herdr matches
/// — or is not an object Herdr would read.
#[must_use]
pub fn with_entry(existing: Option<&str>) -> Programs {
    let mut root = match existing.map(str::trim).filter(|text| !text.is_empty()) {
        None => Map::new(),
        Some(text) => match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(root)) => root,
            _ => return Programs::Keep,
        },
    };
    let programs = root
        .entry("programs")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(programs) = programs else {
        return Programs::Keep;
    };
    if programs.keys().any(|key| key.eq_ignore_ascii_case(KEY)) {
        return Programs::Keep;
    }
    programs.insert(KEY.to_owned(), entry());
    match serde_json::to_string_pretty(&Value::Object(root)) {
        Ok(text) => Programs::Write(text + "\n"),
        Err(_) => Programs::Keep,
    }
}

/// Whether the icon file needs writing: missing, or not this build's
/// (Herdr writes its own shipped icons the same way).
#[must_use]
pub fn icon_needs_write(existing: Option<&[u8]>) -> bool {
    existing != Some(ICON_SVG)
}

#[cfg(test)]
mod tests;
