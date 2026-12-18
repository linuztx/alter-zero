//! Herdr Desktop's profile installer (`docs/cli/herdr.md`), run over pipes
//! with a private app home, as in `tests/plugin_cli.rs`.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

fn installer(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_alter-zero"));
    cmd.args(["herdr", "install"])
        .env("HERDR_APP_HOME", home)
        .env("XDG_CONFIG_HOME", home.join("xdg"))
        .env("HOME", home)
        .env("USERPROFILE", home);
    cmd
}

fn install(cmd: &mut Command) {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.stdout.contains(&0x1b));
}

fn table(home: &Path) -> Value {
    serde_json::from_slice(&fs::read(home.join("programs.json")).unwrap()).unwrap()
}

#[test]
fn desktop_can_identify_and_launch_the_agent_by_its_reported_name() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("Herdr Desktop");
    install(&mut installer(&home));
    let profile = &table(&home)["programs"][alter_zero::herdr::AGENT];
    assert_eq!(profile["name"], alter_zero::APP_NAME);
    assert_eq!(profile["run"], json!(["alter-zero"]));
    assert_eq!(profile["tint"], false);
    let icon = profile["icon"].as_str().unwrap();
    assert_eq!(icon, "my-icons/alter-zero.png");
    assert_eq!(
        fs::read(home.join(icon)).unwrap(),
        include_bytes!("../assets/crest.png")
    );
    assert!(!home.join("xdg").exists());
}

#[test]
fn installing_twice_keeps_personal_choices_and_other_programs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let path = home.join("programs.json");
    let custom = json!({
        "shells": ["xonsh"], "future": 42,
        "programs": {
            "editor": {"name": "My editor"},
            "alter-zero": {"name": "Mine", "icon": "local.png", "run": ["my-wrapper"]}
        }
    });
    fs::write(&path, custom.to_string()).unwrap();
    install(&mut installer(home));
    let installed = table(home);
    assert_eq!(installed["shells"], custom["shells"]);
    assert_eq!(installed["future"], 42);
    assert_eq!(
        installed["programs"]["editor"],
        custom["programs"]["editor"]
    );
    let profile = &installed["programs"]["alter-zero"];
    for field in ["name", "icon", "run"] {
        assert_eq!(profile[field], custom["programs"]["alter-zero"][field]);
    }
    assert!(!home.join("my-icons").exists());
    // Deliberately reformat. An unchanged reinstall should leave the bytes alone.
    let compact = installed.to_string();
    fs::write(&path, &compact).unwrap();
    install(&mut installer(home));
    assert_eq!(fs::read_to_string(path).unwrap(), compact);
}

#[test]
fn malformed_tables_and_alias_conflicts_are_left_intact() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let path = home.join("programs.json");
    for bad in [
        "{",
        "null",
        r#"{"programs":[]}"#,
        r#"{"programs":{"alter-zero":false}}"#,
        r#"{"programs":{"alter-zero":{"run":"alter-zero"}}}"#,
        r#"{"programs":{"editor":false}}"#,
        r#"{"programs":{"personal":{"match":["Alter-Zero"]}}}"#,
        r#"{"programs":{"Alter-Zero":{},"alter-zero":{}}}"#,
        r#"{"shells":[false]}"#,
    ] {
        fs::write(&path, bad).unwrap();
        let out = installer(home).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("programs.json"));
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
        assert!(!home.join("my-icons").exists());
    }
}

#[test]
fn desktop_treats_null_optional_fields_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let profile = json!({
        "name": null, "icon": null, "tint": null, "tile": null, "color": null,
        "run": ["my-wrapper"], "custom": null
    });
    fs::write(
        home.join("programs.json"),
        json!({"programs": {"alter-zero": profile}}).to_string(),
    )
    .unwrap();
    install(&mut installer(home));
    let profile = &table(home)["programs"]["alter-zero"];
    assert_eq!(profile["name"], alter_zero::APP_NAME);
    assert_eq!(profile["icon"], "my-icons/alter-zero.png");
    assert_eq!(profile["tint"], false);
    assert!(profile["tile"].is_string() && profile["color"].is_string());
    assert_eq!(profile["run"], json!(["my-wrapper"]));
    assert_eq!(profile.get("custom"), Some(&Value::Null));
}

#[test]
fn desktop_uses_xdg_then_the_user_home_and_preserves_a_custom_crest() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let xdg = home.join("xdg/herdr-app");
    let icons = xdg.join("my-icons");
    fs::create_dir_all(&icons).unwrap();
    let icon = icons.join("alter-zero.png");
    fs::write(&icon, b"my own icon").unwrap();
    install(installer(home).env("HERDR_APP_HOME", ""));
    assert_eq!(fs::read(icon).unwrap(), b"my own icon");
    assert!(xdg.join("programs.json").exists());
    install(
        installer(home)
            .env_remove("HERDR_APP_HOME")
            .env_remove("XDG_CONFIG_HOME"),
    );
    assert!(home.join(".config/herdr-app/programs.json").exists());
}

#[test]
fn a_differently_cased_key_already_identifies_this_agent() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    fs::write(
        home.join("programs.json"),
        r#"{"programs":{"Alter-Zero":{"name":"Custom"}}}"#,
    )
    .unwrap();
    install(&mut installer(home));
    let programs = &table(home)["programs"];
    assert_eq!(programs.as_object().unwrap().len(), 1);
    assert_eq!(programs["Alter-Zero"]["name"], "Custom");
    assert_eq!(programs["Alter-Zero"]["run"], json!(["alter-zero"]));
}

#[cfg(unix)]
#[test]
fn the_installer_never_replaces_a_programs_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let path = home.join("programs.json");
    let original = home.join("original.json");
    fs::write(&original, "{}").unwrap();
    std::os::unix::fs::symlink(&original, &path).unwrap();
    assert_eq!(installer(home).output().unwrap().status.code(), Some(1));
    assert!(path.is_symlink());
    assert_eq!(fs::read_to_string(original).unwrap(), "{}");
}
