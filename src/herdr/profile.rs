//! The one-time Herdr Desktop profile install (`docs/cli/herdr.md`).
//! Herdr looks the OSC 7501 app up in its own programs.json on the viewing
//! machine. No session writes to that file, including a session inside Herdr.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde_json::{Map, Value, json};
use tempfile::NamedTempFile;

use super::AGENT;

/// Herdr rewrites its own icons/ directory on startup.
const ICON: &str = "my-icons/alter-zero.png";
const CREST: &[u8] = include_bytes!("../../assets/crest.png");

/// Herdr rejects the entire table if any known field has the wrong type.
/// Validate those fields while leaving unknown ones in the file.
fn string_list<'a>(object: &'a Map<String, Value>, key: &str) -> io::Result<&'a [Value]> {
    let Some(value) = object.get(key) else {
        return Ok(&[]);
    };
    value
        .as_array()
        .filter(|values| values.iter().all(Value::is_string))
        .map(Vec::as_slice)
        .ok_or_else(|| io::Error::other(format!("expected {key} to be a list of strings")))
}

/// Herdr matches keys case-insensitively, before checking aliases. Adding
/// an explicit key over another program's alias would hijack that profile.
fn profile_key(programs: &Map<String, Value>) -> io::Result<String> {
    let mut key = None;
    let mut alias = None;
    for (name, program) in programs {
        let entry = program
            .as_object()
            .ok_or_else(|| io::Error::other(format!("expected an object for {name}")))?;
        for (field, value) in entry {
            let valid = match field.as_str() {
                "name" | "icon" | "tile" | "color" => value.is_string(),
                "tint" => value.is_boolean(),
                _ => true,
            };
            if !valid && !value.is_null() {
                return Err(io::Error::other(format!("invalid {field} for {name}")));
            }
        }
        string_list(entry, "run")?;
        if string_list(entry, "match")?
            .iter()
            .any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(AGENT)))
        {
            alias = Some(name);
        }
        if name.eq_ignore_ascii_case(AGENT) && key.replace(name).is_some() {
            return Err(io::Error::other(format!("multiple entries match {AGENT}")));
        }
    }
    match (key, alias) {
        (Some(name), _) => Ok(name.clone()),
        (None, Some(name)) => Err(io::Error::other(format!("{name} already matches {AGENT}"))),
        (None, None) => Ok(AGENT.to_owned()),
    }
}

/// Fill in missing fields and keep personal overrides. Return whether the
/// table changed and whether this profile uses the bundled icon.
fn merge(table: &mut Map<String, Value>) -> io::Result<(bool, bool)> {
    string_list(table, "shells")?;
    string_list(table, "interpreters")?;
    let programs = table
        .entry("programs")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| io::Error::other("expected a programs object"))?;
    let key = profile_key(programs)?;
    let entry = programs
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| io::Error::other(format!("expected a {AGENT} object")))?;
    let crest = entry
        .get("icon")
        .and_then(Value::as_str)
        .is_none_or(|icon| icon == ICON);
    // Herdr deserializes null optional fields as absent, including tint,
    // which would otherwise default to true and treat the PNG as a glyph.
    let mut changed = false;
    let mut fill = |field: &str, default: Value| {
        let value = entry.entry(field).or_insert(Value::Null);
        if value.is_null() {
            *value = default;
            changed = true;
        }
    };
    fill("name", json!(crate::APP_NAME));
    // Every install supplies the full name. The optional az link may be
    // absent on a remote machine, or may start Azure CLI there.
    fill("run", json!([crate::cli::FULL_NAME]));
    fill("tile", json!("#1c1d21"));
    fill("color", json!("#ffffff"));
    if crest {
        fill("icon", json!(ICON));
        fill("tint", Value::Bool(false));
    }
    Ok((changed, crest))
}

/// Refuse to replace a symlink or read a device as configuration.
fn existing(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Ok(_) => Err(io::Error::other(format!(
            "{} is not a regular file",
            path.display()
        ))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Install the profile in Herdr Desktop's configuration directory. Make
/// the icon available before Herdr sees the table change on its file watch.
pub fn install(home: &Path) -> io::Result<()> {
    let path = home.join("programs.json");
    let original = existing(&path)?;
    let mut table = match &original {
        Some(_) => serde_json::from_slice(&fs::read(&path)?)?,
        None => Map::new(),
    };
    let (changed, crest) = merge(&mut table)?;
    let icon = home.join(ICON);
    if crest && existing(&icon)?.is_none() {
        let icons = icon.parent().expect("the bundled icon has a directory");
        fs::create_dir_all(icons)?;
        let mut file = NamedTempFile::new_in(icons)?;
        file.write_all(CREST)?;
        file.persist_noclobber(icon)?;
    }
    if changed {
        let mut file = NamedTempFile::new_in(home)?;
        serde_json::to_writer_pretty(&mut file, &table)?;
        writeln!(file)?;
        if let Some(meta) = original {
            file.as_file().set_permissions(meta.permissions())?;
            file.persist(path)?;
        } else {
            file.persist_noclobber(path)?;
        }
    }
    Ok(())
}
