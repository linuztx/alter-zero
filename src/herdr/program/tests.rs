use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;

fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |key| map.get(key).cloned()
}

fn written(edit: Programs) -> Value {
    match edit {
        Programs::Write(text) => {
            assert!(text.ends_with('\n'), "a file ends on a newline: {text:?}");
            serde_json::from_str(&text).expect("valid JSON")
        }
        Programs::Keep => panic!("expected a write"),
    }
}

// ===== where Herdr keeps its folder =====

#[test]
fn the_folder_is_herdrs_own_choice_of_home() {
    // Herdr's `app_dir`: HERDR_APP_HOME, else $XDG_CONFIG_HOME/herdr-app,
    // else ~/.config/herdr-app — on every platform, macOS included.
    let home = Some(Path::new("/home/me"));
    assert_eq!(
        app_dir(vars(&[]), home),
        Some(PathBuf::from("/home/me/.config/herdr-app"))
    );
    assert_eq!(
        app_dir(vars(&[("XDG_CONFIG_HOME", "/xdg")]), home),
        Some(PathBuf::from("/xdg/herdr-app"))
    );
    assert_eq!(
        app_dir(
            vars(&[("XDG_CONFIG_HOME", "/xdg"), ("HERDR_APP_HOME", "/h")]),
            home
        ),
        Some(PathBuf::from("/h"))
    );
}

#[test]
fn an_empty_variable_is_no_variable_and_no_home_is_no_folder() {
    let home = Some(Path::new("/home/me"));
    assert_eq!(
        app_dir(
            vars(&[("HERDR_APP_HOME", ""), ("XDG_CONFIG_HOME", "")]),
            home
        ),
        Some(PathBuf::from("/home/me/.config/herdr-app"))
    );
    assert_eq!(app_dir(vars(&[]), None), None);
    assert_eq!(
        app_dir(vars(&[("HERDR_APP_HOME", "/h")]), None),
        Some(PathBuf::from("/h")),
        "the variable needs no home"
    );
}

// ===== the entry =====

#[test]
fn the_entry_is_keyed_on_the_name_every_report_carries() {
    // Herdr finds a terminal's program by the OSC 7501 `app`, and the key
    // must be that exact name.
    assert_eq!(KEY, crate::herdr::AGENT);
    let entry = entry();
    assert_eq!(entry["name"], "Alter Zero");
    assert_eq!(entry["icon"], ICON);
    assert_eq!(entry["tint"], false, "a PNG is drawn as a picture");
    assert_eq!(entry["run"], json!(["alter-zero"]));
    assert!(
        entry.get("match").is_none(),
        "no other process names: `az` is Azure CLI's too, and Herdr names a \
         terminal by the program it runs"
    );
}

#[test]
fn the_icon_is_the_crest_svg() {
    // An SVG, as every icon Herdr ships, so it stays sharp at every size,
    // drawn as a picture on the tile, which gives it its dark ground.
    assert_eq!(ICON, "icons/alter-zero.svg");
    let svg = std::str::from_utf8(ICON_SVG).expect("text");
    assert!(svg.starts_with("<svg "), "{svg}");
    assert!(
        svg.contains(r##"stop-color="#89dceb""##),
        "the banner's wash"
    );
    assert!(
        !svg.contains("<script") && !svg.contains("href"),
        "nothing but shapes"
    );
}

// ===== programs.json, read, modified, written =====

#[test]
fn no_file_is_a_file_with_the_entry_alone() {
    for missing in [None, Some(""), Some(" \n\t")] {
        assert_eq!(
            written(with_entry(missing)),
            json!({ "programs": { "alter-zero": entry() } }),
            "{missing:?}"
        );
    }
}

#[test]
fn the_entry_joins_what_the_file_holds_in_its_order() {
    let mine = r#"{ "shells": ["xonsh"],
        "programs": { "lazygit": { "name": "Git" }, "mytool": { "tint": true } } }"#;
    let after = written(with_entry(Some(mine)));
    assert_eq!(after["shells"], json!(["xonsh"]));
    assert_eq!(after["programs"]["lazygit"], json!({ "name": "Git" }));
    let keys: Vec<&String> = after["programs"].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        ["lazygit", "mytool", "alter-zero"],
        "appended, order kept"
    );
}

#[test]
fn a_file_without_programs_gains_the_key() {
    let after = written(with_entry(Some(r#"{"shells":["xonsh"]}"#)));
    assert_eq!(after["programs"]["alter-zero"], entry());
    assert_eq!(after["shells"], json!(["xonsh"]));
}

#[test]
fn an_entry_the_person_wrote_is_theirs() {
    // Their name, icon or colours win, whatever they say, and so does a key
    // spelled in another case, which Herdr matches too.
    for theirs in [
        r#"{"programs":{"alter-zero":{"name":"AZ"}}}"#,
        r#"{"programs":{"alter-zero":{}}}"#,
        r##"{"programs":{"Alter-Zero":{"tile":"#000000"}}}"##,
    ] {
        assert_eq!(with_entry(Some(theirs)), Programs::Keep, "{theirs}");
    }
}

#[test]
fn a_file_herdr_cannot_read_is_left_alone() {
    // Herdr reports a broken file to the person; rewriting it would throw
    // away what they were in the middle of writing.
    for broken in [
        "{ \"programs\": { ",
        "[]",
        "null",
        r#"{"programs": []}"#,
        r#"{"programs": "x"}"#,
    ] {
        assert_eq!(with_entry(Some(broken)), Programs::Keep, "{broken}");
    }
}

#[test]
fn a_file_herdr_would_reject_is_left_alone() {
    // Herdr drops the person's whole table when one field has the wrong
    // type, so a file like this is theirs to fix, not ours to add to.
    for rejected in [
        r#"{"shells": "zsh"}"#,
        r#"{"interpreters": [1]}"#,
        r#"{"programs": {"lazygit": "Git"}}"#,
        r#"{"programs": {"lazygit": {"name": 7}}}"#,
        r#"{"programs": {"lazygit": {"icon": true}}}"#,
        r#"{"programs": {"lazygit": {"tint": "no"}}}"#,
        r#"{"programs": {"lazygit": {"tile": 0}}}"#,
        r#"{"programs": {"lazygit": {"color": []}}}"#,
        r#"{"programs": {"lazygit": {"run": "lazygit"}}}"#,
        r#"{"programs": {"lazygit": {"run": null}}}"#,
        r#"{"programs": {"lazygit": {"match": ["lg", 2]}}}"#,
    ] {
        assert_eq!(with_entry(Some(rejected)), Programs::Keep, "{rejected}");
    }
}

#[test]
fn what_herdr_reads_as_absent_is_no_reason_to_stop() {
    // A null optional field and a field Herdr does not know are fine.
    let fine = r#"{"programs": {"lazygit": {"name": null, "tint": null, "note": 1}}}"#;
    assert_eq!(
        written(with_entry(Some(fine)))["programs"]["alter-zero"],
        entry()
    );
}

#[test]
fn a_program_that_already_answers_to_the_name_is_left_to_it() {
    // Herdr matches a key before a `match` name, so adding our key would
    // take the name away from the person's program.
    for theirs in [
        r#"{"programs": {"mine": {"match": ["alter-zero"]}}}"#,
        r#"{"programs": {"mine": {"match": ["ALTER-ZERO"]}}}"#,
    ] {
        assert_eq!(with_entry(Some(theirs)), Programs::Keep, "{theirs}");
    }
}

// ===== the icon =====

#[test]
fn the_icon_is_written_when_missing_or_not_ours() {
    assert!(icon_needs_write(None));
    assert!(icon_needs_write(Some(b"an older crest")));
    assert!(!icon_needs_write(Some(ICON_SVG)));
}
