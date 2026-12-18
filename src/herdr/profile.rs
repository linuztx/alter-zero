//! Herdr Desktop's profile for the agent reported over OSC 7501
//! (`docs/cli/herdr.md`). A session inside herdr-core adds it only when
//! the desktop's local program table has no entry for the agent.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde_json::{Map, Value, json};
use tempfile::NamedTempFile;

use super::AGENT;

/// Follow Herdr's custom icon example and keep the Crest separate from bundled artwork.
const ICON: &str = "my-icons/alter-zero.svg";
const CREST: &[u8] = include_bytes!("../../assets/crest.svg");

/// Read the same fields as Herdr. Deserializing directly into a Value
/// would silently discard the first of two "programs" fields, for example.
/// Unknown fields stay in the original document we use for the merge.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Table {
    #[serde(rename = "shells")]
    _shells: Vec<String>,
    #[serde(rename = "interpreters")]
    _interpreters: Vec<String>,
    programs: BTreeMap<String, Program>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Program {
    icon: Option<String>,
    #[serde(rename = "match")]
    aliases: Vec<String>,
    #[serde(rename = "name")]
    _name: Option<String>,
    #[serde(rename = "tile")]
    _tile: Option<String>,
    #[serde(rename = "color")]
    _color: Option<String>,
    #[serde(rename = "tint")]
    _tint: Option<bool>,
    #[serde(rename = "run")]
    _run: Vec<String>,
}

/// Herdr matches keys case-insensitively, before checking aliases. Adding
/// an explicit key over another program's alias would hijack that profile.
fn profile(table: &Table) -> io::Result<Option<&Program>> {
    let mut found = None;
    let mut alias = None;
    for (name, entry) in &table.programs {
        if entry.aliases.iter().any(|v| v.eq_ignore_ascii_case(AGENT)) {
            alias = Some(name);
        }
        if name.eq_ignore_ascii_case(AGENT) && found.replace(entry).is_some() {
            return Err(io::Error::other(format!("multiple entries match {AGENT}")));
        }
    }
    if let (None, Some(name)) = (found, alias) {
        return Err(io::Error::other(format!("{name} already matches {AGENT}")));
    }
    Ok(found)
}

/// Herdr also matches process names. The optional `az` link may belong to
/// Azure CLI, so only register the full name.
fn entry() -> Value {
    json!({
        "name": crate::APP_NAME,
        "run": [crate::cli::FULL_NAME],
        "icon": ICON,
        "tint": false,
        "tile": "#1c1d21",
        "color": "#ffffff"
    })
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

/// This is the first shipped icon. Any differing artwork is the user's.
fn install_crest(home: &Path) -> io::Result<()> {
    let icon = home.join(ICON);
    let icons = icon.parent().expect("the bundled icon has a directory");
    match icons.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(io::Error::other("expected my-icons to be a directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(icons)?,
        Err(e) => return Err(e),
    }
    if existing(&icon)?.is_none() {
        let mut file = NamedTempFile::new_in(icons)?;
        file.write_all(CREST)?;
        file.persist_noclobber(icon)?;
    }
    Ok(())
}

/// Add a missing program to an existing Herdr Desktop home. Make the
/// icon available before Herdr sees the table change on its file watch.
pub fn install(home: &Path) -> io::Result<()> {
    if !home.is_dir() {
        return Ok(());
    }
    let path = home.join("programs.json");
    let original = existing(&path)?;
    let bytes = match &original {
        Some(_) => fs::read(&path)?,
        None => b"{}".to_vec(),
    };
    let table: Table = serde_json::from_slice(&bytes)?;
    if let Some(profile) = profile(&table)? {
        if profile.icon.as_deref() == Some(ICON) {
            install_crest(home)?;
        }
        return Ok(());
    }
    // Renaming a file over a read-only table would bypass its permissions.
    if original
        .as_ref()
        .is_some_and(|m| m.permissions().readonly())
    {
        return Ok(());
    }
    // Only a new entry needs the rest of the document. Keep the order
    // and unknown fields that the typed reader above does not need.
    let mut table: Map<String, Value> = serde_json::from_slice(&bytes)?;
    let programs = table
        .entry("programs")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| io::Error::other("expected a programs object"))?;
    if !programs.values().all(Value::is_object) {
        return Err(io::Error::other("expected program objects"));
    }
    programs.insert(AGENT.to_owned(), entry());
    install_crest(home)?;
    let mut file = NamedTempFile::new_in(home)?;
    serde_json::to_writer_pretty(&mut file, &table)?;
    writeln!(file)?;
    if original.is_some() {
        replace_if_unchanged(file, &path, &bytes)?;
    } else {
        file.persist_noclobber(path)?;
    }
    Ok(())
}

/// Another session or an editor may have changed the table while we
/// installed the icon. Defer registration to the next launch in that case.
fn replace_if_unchanged(file: NamedTempFile, path: &Path, original: &[u8]) -> io::Result<()> {
    let Some(meta) = existing(path)? else {
        return Ok(());
    };
    if !meta.permissions().readonly() && fs::read(path)? == original {
        file.as_file().set_permissions(meta.permissions())?;
        file.persist(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_without_a_desktop_never_gets_an_app_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("herdr-app");
        install(&home).unwrap();
        assert!(!home.exists());
    }

    #[test]
    fn a_fresh_profile_names_and_launches_the_reported_agent_with_a_full_color_svg() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        install(home).unwrap();
        let table: Value =
            serde_json::from_slice(&fs::read(home.join("programs.json")).unwrap()).unwrap();
        assert_eq!(
            table["programs"][AGENT],
            json!({
                "name": crate::APP_NAME,
                "run": ["alter-zero"],
                "icon": "my-icons/alter-zero.svg",
                "tint": false,
                "tile": "#1c1d21",
                "color": "#ffffff"
            })
        );
        assert_eq!(fs::read(home.join(ICON)).unwrap(), CREST);
        assert!(CREST.starts_with(b"<svg "));
    }

    #[test]
    fn an_existing_profile_keeps_even_the_fields_the_user_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let path = home.join("programs.json");
        for original in [
            r#"{"programs":{"alter-zero":{}}}"#,
            r#"{"programs":{"Alter-Zero":{"name":"Mine","icon":"local.png","run":["wrapper"]}}}"#,
        ] {
            fs::write(&path, original).unwrap();
            install(home).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            assert!(!home.join("my-icons").exists());
        }
    }

    #[test]
    fn an_explicit_reference_restores_a_missing_crest_and_keeps_personal_artwork() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let path = home.join("programs.json");
        let original = r#"{"programs":{"Alter-Zero":{"icon":"my-icons/alter-zero.svg"}}}"#;
        fs::write(&path, original).unwrap();
        install(home).unwrap();
        let icon = home.join(ICON);
        assert_eq!(fs::read(&icon).unwrap(), CREST);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::write(&icon, b"my own icon").unwrap();
        install(home).unwrap();
        assert_eq!(fs::read(&icon).unwrap(), b"my own icon");
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn the_entry_joins_the_table_once_and_preserves_unknown_keys() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let path = home.join("programs.json");
        let original = json!({
            "future": 42, "shells": ["xonsh"], "interpreters": ["pipx"],
            "programs": {"editor": {"name": "My editor", "icon": null, "custom": [1]}}
        });
        fs::write(&path, original.to_string()).unwrap();
        install(home).unwrap();
        let mut table: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let compact = table.to_string();
        let programs = table["programs"].as_object_mut().unwrap();
        assert_eq!(programs.keys().next_back().unwrap(), AGENT);
        assert!(programs.remove(AGENT).is_some());
        assert_eq!(table, original);
        fs::write(&path, &compact).unwrap();
        install(home).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), compact);
    }

    #[test]
    fn invalid_tables_and_existing_aliases_are_left_intact() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let path = home.join("programs.json");
        for bad in [
            "{",
            "null",
            r#"{"programs":[]}"#,
            r#"{"programs":{"personal":{}},"programs":{}}"#,
            r#"{"programs":{"editor":{"name":"A","name":"B"}}}"#,
            r#"{"programs":{"editor":false}}"#,
            r#"{"programs":{"editor":{"run":"editor"}}}"#,
            r#"{"programs":{"editor":{"tint":"true"}}}"#,
            r#"{"programs":{"personal":{"match":["Alter-Zero"]}}}"#,
            r#"{"programs":{"Alter-Zero":{},"alter-zero":{}}}"#,
            r#"{"shells":[false]}"#,
        ] {
            fs::write(&path, bad).unwrap();
            assert!(install(home).is_err(), "{bad}");
            assert_eq!(fs::read_to_string(&path).unwrap(), bad);
            assert!(!home.join("my-icons").exists());
        }
    }

    #[test]
    fn a_table_changed_while_installing_the_icon_keeps_the_newer_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("programs.json");
        let original = br#"{"programs":{}}"#;
        fs::write(&path, original).unwrap();
        let pending = NamedTempFile::new_in(dir.path()).unwrap();
        let edited = br#"{"programs":{"editor":{}}}"#;
        fs::write(&path, edited).unwrap();
        replace_if_unchanged(pending, &path, original).unwrap();
        assert_eq!(fs::read(&path).unwrap(), edited);
        fs::remove_file(&path).unwrap();
        let pending = NamedTempFile::new_in(dir.path()).unwrap();
        replace_if_unchanged(pending, &path, original).unwrap();
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_program_table_stays_read_only_even_in_a_writable_directory() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("programs.json");
        fs::write(&path, "{}").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        install(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "{}");
        assert!(!dir.path().join("my-icons").exists());
    }

    #[cfg(unix)]
    #[test]
    fn linked_tables_and_icon_paths_never_redirect_an_install() {
        use std::os::unix::fs::symlink;

        for linked in ["programs.json", "my-icons", ICON] {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path();
            let link = home.join(linked);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            let outside = tempfile::tempdir().unwrap();
            let original = outside.path().join("original");
            fs::write(&original, "{}").unwrap();
            let target = if linked == "my-icons" {
                outside.path()
            } else {
                &original
            };
            symlink(target, &link).unwrap();
            assert!(install(home).is_err(), "{linked}");
            assert!(link.is_symlink());
            assert_eq!(fs::read_to_string(original).unwrap(), "{}");
            assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
        }
    }
}
