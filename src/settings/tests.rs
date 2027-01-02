//! The `/settings` pure model: the row inventory, value rendering, cycling,
//! availability, and the `settings.json` round-trip. See `docs/config/settings.md`.

use super::*;

/// The permission posture a session with permissions on would carry.
const MANUAL: Option<PermissionMode> = Some(PermissionMode::Manual);

/// Cycle `key` `times` times from `start`, returning every value it showed.
fn cycle_values(mut s: SessionSettings, key: SettingKey, times: usize) -> Vec<String> {
    let mut out = vec![s.value_text(key, MANUAL)];
    for _ in 0..times {
        assert!(s.cycle(key), "{key:?} should cycle");
        out.push(s.value_text(key, MANUAL));
    }
    out
}

#[test]
fn every_setting_has_a_label_and_a_description() {
    // The menu renders both columns for every row, and the description line
    // under the list is never blank — a row with an empty one would show a
    // stray gap the layout still reserves.
    for &key in SettingKey::ALL {
        assert!(!key.label().is_empty(), "{key:?} has no label");
        assert!(!key.description().is_empty(), "{key:?} has no description");
    }
}

#[test]
fn the_labels_are_unique() {
    // Type-to-search matches on the label, so two rows sharing one would be
    // indistinguishable in the filtered list.
    let mut labels: Vec<&str> = SettingKey::ALL.iter().map(|k| k.label()).collect();
    labels.sort_unstable();
    let before = labels.len();
    labels.dedup();
    assert_eq!(labels.len(), before, "duplicate setting labels");
}

#[test]
fn the_defaults_match_the_pre_feature_behaviour() {
    // /settings must change nothing until the user touches it: every default
    // is what the app did before the menu existed — with the deliberate
    // divergences pinned by their own tests below.
    let s = SessionSettings::default();
    assert_eq!(s.error_retry, crate::llm::retry::MAX_RETRIES);
    assert!(s.tools, "tools were on by default");
    assert!(s.auto_compact);
    assert!(s.project_docs);
    assert_eq!(s.temperature, None, "no temperature is sent by default");
    // The app ships UNCAPPED where the library's backstop was 20 rounds —
    // see the dedicated test below and `docs/config/settings.md`.
    assert_eq!(s.max_tool_calls, 0);
}

#[test]
fn thinking_is_hidden_until_a_directory_shows_it() {
    // The deliberate divergence: the chain-of-thought used to stream unless
    // it was turned off (docs/rendering/thinking-stream.md).
    let s = SessionSettings::default();
    assert!(s.hide_thinking);
    assert!(!s.show_thinking());
    assert_eq!(s.to_json().trim(), "{}", "the default stays off the wire");

    // Showing it is what the directory's entry records, and it reads back.
    let mut file = SettingsFile::default();
    let live = SessionSettings {
        hide_thinking: false,
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::HideThinking, &live);
    let json = file.to_json();
    assert!(json.contains(r#""hide_thinking": false"#), "{json}");
    let back = SettingsFile::parse(&json);
    assert!(back.settings_for("/a").show_thinking());
    assert!(!back.settings_for("/b").show_thinking());

    // A file from when `true` was the value worth recording still hides it,
    // and one that never named the row takes the new default.
    assert!(!SessionSettings::parse(r#"{"hide_thinking":true}"#).show_thinking());
    assert!(!SessionSettings::parse(r#"{"error_retry":5}"#).show_thinking());
}

#[test]
fn hooks_are_on_until_a_directory_turns_them_off() {
    // Hooks run by default — each one once the user trusts it in the startup
    // review (docs/config/config-review.md). Turning them off is exactly what the
    // directory's entry records, and the default stays off the wire.
    let s = SessionSettings::default();
    assert!(s.hooks, "hooks are on by default");
    assert!(s.hooks_active());
    assert_eq!(s.to_json().trim(), "{}");
    let mut off = s;
    assert!(off.cycle(SettingKey::Hooks));
    assert!(!off.hooks_active());
    let json = off.to_json();
    assert!(json.contains("\"hooks\": false"), "{json}");
    assert_eq!(SessionSettings::parse(&json), off);
}

#[test]
fn mcp_is_on_until_a_directory_turns_it_off() {
    // The Hooks posture (docs/extensions/mcp.md): every enabled server connects by
    // default, and turning MCP off is exactly what the directory's entry
    // records — the default stays off the wire.
    let s = SessionSettings::default();
    assert!(s.mcp, "MCP is on by default");
    assert!(s.mcp_active());
    assert_eq!(s.value_text(SettingKey::Mcp, MANUAL), "on");
    assert_eq!(s.to_json().trim(), "{}");
    let mut off = s;
    assert!(off.cycle(SettingKey::Mcp));
    assert!(!off.mcp_active());
    assert_eq!(off.value_text(SettingKey::Mcp, MANUAL), "off");
    let json = off.to_json();
    assert!(json.contains("\"mcp\": false"), "{json}");
    assert_eq!(SessionSettings::parse(&json), off);
    assert!(off.cycle(SettingKey::Mcp));
    assert!(off.mcp, "a boolean: back on");
}

#[test]
fn the_mcp_row_follows_hooks_and_skills() {
    // The three rows that switch the session's extensions on or off, read
    // together — each a session-wide switch over a set the user manages
    // somewhere else (`/hooks`, `/skills`, `/mcp`).
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(at(SettingKey::Skills), at(SettingKey::Hooks) + 1);
    assert_eq!(at(SettingKey::Mcp), at(SettingKey::Skills) + 1);
    assert_eq!(SettingKey::Mcp.label(), "MCP");
    let description = SettingKey::Mcp.description();
    assert!(description.contains("MCP servers"), "{description}");
    assert!(
        description.contains("/mcp"),
        "it says each server keeps its own switch: {description}"
    );
}

#[test]
fn the_tool_search_row_closes_the_extension_switches_and_cycles_auto_on_off() {
    // docs/tools/tool-search.md *When tools defer*: whether the MCP row's
    // servers send their schemas with every request, read after the
    // switches that decide which tools there are.
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(at(SettingKey::ToolSearch), at(SettingKey::ImageGen) + 1);
    assert_eq!(SettingKey::ToolSearch.label(), "Tool search");
    let s = SessionSettings::default();
    assert_eq!(s.tool_search, ToolSearchMode::Auto);
    assert_eq!(
        cycle_values(s, SettingKey::ToolSearch, 3),
        ["auto", "on", "off", "auto"]
    );
}

#[test]
fn a_tool_search_row_with_no_mcp_server_is_unavailable_and_keeps_its_value() {
    // Nothing to defer, with no server and a model that loads no tool
    // itself: the MCP row's rule. With Tools off it stays available, as
    // Skills and Image generation do — nothing is offered, and its value
    // waits for Tools to come back.
    let mut s = SessionSettings {
        tool_search: ToolSearchMode::On,
        ..SessionSettings::default()
    };
    s.availability.mcp = false;
    s.availability.native_tools = false;
    assert!(!s.is_available(SettingKey::ToolSearch, MANUAL));
    assert_eq!(
        s.value_text(SettingKey::ToolSearch, MANUAL),
        UNAVAILABLE_LABEL
    );
    assert!(!s.cycle(SettingKey::ToolSearch), "unavailable rows refuse");
    assert_eq!(
        s.tool_search,
        ToolSearchMode::On,
        "…and leave the value alone"
    );
    let mut s = SessionSettings {
        tools: false,
        ..SessionSettings::default()
    };
    assert!(s.is_available(SettingKey::ToolSearch, MANUAL));
    assert!(s.cycle(SettingKey::ToolSearch));
}

#[test]
fn a_tool_search_row_is_available_with_no_mcp_server_where_the_model_loads_tools_itself() {
    // docs/tools/tool-search.md *Built-in tools*: there the companions
    // defer, so the row has something to decide without a server.
    let mut s = SessionSettings::default();
    s.availability.mcp = false;
    s.availability.native_tools = true;
    assert!(s.is_available(SettingKey::ToolSearch, MANUAL));
    assert!(s.cycle(SettingKey::ToolSearch));
    assert_eq!(s.tool_search, ToolSearchMode::On);
}

#[test]
fn an_env_seeded_tool_search_is_saved_by_name_only_once_its_row_is_cycled() {
    // `ALTER_ZERO_TOOL_SEARCH=off` rides the live blob for one run: cycling
    // another row must not write it, cycling this one does.
    let live = SessionSettings {
        tool_search: ToolSearchMode::Off,
        ..SessionSettings::default()
    };
    let json = live.to_json();
    assert!(json.contains(r#""tool_search": "off""#), "{json}");
    assert_eq!(
        SessionSettings::parse(&json).tool_search,
        ToolSearchMode::Off
    );
    let mut file = SettingsFile::default();
    file.record_value("/a", SettingKey::ErrorRetry, &live);
    assert_eq!(
        file.settings_for("/a").tool_search,
        ToolSearchMode::Auto,
        "the override did not stick"
    );
    file.record_value("/a", SettingKey::ToolSearch, &live);
    assert_eq!(file.settings_for("/a").tool_search, ToolSearchMode::Off);
}

#[test]
fn an_mcp_row_with_no_servers_is_unavailable_and_keeps_its_preference() {
    // No server declared anywhere: nothing to connect, so the row says so
    // rather than offering a toggle that can never do anything — the Hooks
    // and Skills rule. The stored preference survives for a session that
    // has servers.
    let mut s = SessionSettings::default();
    s.availability.mcp = false;
    assert!(!s.is_available(SettingKey::Mcp, MANUAL));
    assert!(!s.mcp_active(), "the host's verdict wins");
    assert_eq!(s.value_text(SettingKey::Mcp, MANUAL), UNAVAILABLE_LABEL);
    assert!(!s.cycle(SettingKey::Mcp), "unavailable rows refuse");
    assert!(s.mcp, "…and leave the value alone");
}

#[test]
fn a_cycled_mcp_row_is_what_the_directory_records_and_its_override_never_sticks() {
    // `ALTER_ZERO_MCP=0` rides the live blob for one run: cycling another row
    // must not write it, cycling this one does — in this directory only.
    let live = SessionSettings {
        mcp: false,
        error_retry: 10,
        ..SessionSettings::default()
    };
    let mut file = SettingsFile::default();
    file.record_value("/a", SettingKey::ErrorRetry, &live);
    assert!(file.settings_for("/a").mcp, "the override did not stick");
    file.record_value("/a", SettingKey::Mcp, &live);
    assert!(!file.settings_for("/a").mcp, "the cycled key is saved");
    assert!(
        file.settings_for("/b").mcp,
        "another directory keeps the default"
    );
    let back = SettingsFile::parse(&file.to_json());
    assert!(!back.settings_for("/a").mcp);
}

#[test]
fn checkpoints_are_off_until_a_directory_turns_them_on() {
    // A whole-cwd `git add -A` before the first frame, so a directory opts
    // in rather than out (docs/config/per-directory-state.md). Turning them on is
    // exactly what its entry records, and the default stays off the wire.
    let s = SessionSettings::default();
    assert!(!s.checkpoints, "checkpoints are off until turned on");
    assert!(!s.checkpoints_active());
    let mut on = s;
    assert!(on.cycle(SettingKey::Checkpoints));
    assert!(on.checkpoints_active());
    let json = on.to_json();
    assert!(json.contains("\"checkpoints\": true"), "{json}");
    assert_eq!(SessionSettings::parse(&json), on);
}

#[test]
fn verbose_output_is_off_so_reads_and_searches_collapse_by_default() {
    // Claude Code's `verbose: false` default (docs/tools/tool-groups.md): a run of
    // reads, searches and listings collapses into one line until a user
    // asks to see every call. Off stays off the wire; on is what the
    // directory's entry records.
    let s = SessionSettings::default();
    assert!(!s.verbose, "collapsed by default");
    assert_eq!(s.value_text(SettingKey::Verbose, MANUAL), "off");
    assert_eq!(s.to_json().trim(), "{}");
    let mut on = s;
    assert!(on.cycle(SettingKey::Verbose));
    assert!(on.verbose);
    let json = on.to_json();
    assert!(json.contains("\"verbose\": true"), "{json}");
    assert_eq!(SessionSettings::parse(&json), on);
}

#[test]
fn verbose_output_sits_beside_hide_thinking() {
    // The two rows that decide what the conversation shows of the model's
    // work, read together.
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(at(SettingKey::Verbose), at(SettingKey::HideThinking) + 1);
    assert_eq!(SettingKey::Verbose.label(), "Verbose output");
}

#[test]
fn a_cycled_verbose_row_is_what_the_directory_records() {
    let mut file = SettingsFile::default();
    let live = SessionSettings {
        verbose: true,
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::Verbose, &live);
    assert!(file.settings_for("/a").verbose, "the cycled key is saved");
    assert!(
        !file.settings_for("/b").verbose,
        "another directory keeps the default"
    );
}

#[test]
fn a_switch_reads_on_or_off_and_goes_back_and_forth() {
    // `Hide thinking  on`, not `true`: the words the family's switches take,
    // and what Tool search and Terminal title already call their own ends.
    for key in [
        SettingKey::HideThinking,
        SettingKey::Verbose,
        SettingKey::Tools,
        SettingKey::Checkpoints,
        SettingKey::AutoCompact,
        SettingKey::ProjectDocs,
        SettingKey::Mcp,
    ] {
        let seen = cycle_values(SessionSettings::default(), key, 2);
        assert_eq!(seen[0], seen[2], "{key:?} returns to where it started");
        assert_ne!(seen[0], seen[1], "{key:?} actually moved");
        assert!(
            seen.iter().all(|v| v == "on" || v == "off"),
            "{key:?} is a switch: {seen:?}"
        );
    }
}

#[test]
fn max_tool_calls_defaults_to_no_limit_and_cycles_the_offered_ceilings() {
    // 0 is the default *and* the "no limit" value: cutting a long agentic
    // task off part-way leaves its work half-done, and Esc is already the
    // stop button. The offered ceilings are for those who want a hard one.
    // The page says so in words: a bare `0` reads as no calls at all.
    let s = SessionSettings::default();
    assert_eq!(s.max_tool_calls, 0, "uncapped by default");
    assert_eq!(s.value_text(SettingKey::MaxToolCalls, MANUAL), "no limit");

    let seen = cycle_values(
        SessionSettings::default(),
        SettingKey::MaxToolCalls,
        TOOL_CALL_CHOICES.len(),
    );
    assert_eq!(seen.first().unwrap(), "no limit");
    assert_eq!(
        seen.last().unwrap(),
        "no limit",
        "the cycle wraps back to no limit"
    );
    for choice in TOOL_CALL_CHOICES.iter().filter(|&&choice| choice > 0) {
        assert!(
            seen.contains(&choice.to_string()),
            "{choice} never appeared in {seen:?}"
        );
    }
    // The ceiling counts calls, a parallel batch of them one round
    // (docs/config/settings.md *The ceiling counts calls, not rounds*).
    let description = SettingKey::MaxToolCalls.description();
    assert!(!description.contains("rounds"), "{description:?}");
    assert!(
        TOOL_CALL_CHOICES.contains(&crate::llm::agent::MAX_TOOL_ITERATIONS),
        "the library's own backstop is one of the offered ceilings"
    );
}

#[test]
fn error_retry_cycles_the_offered_counts_and_wraps() {
    let seen = cycle_values(
        SessionSettings::default(),
        SettingKey::ErrorRetry,
        RETRY_CHOICES.len(),
    );
    // Starts at the default (3), walks the rest, and comes back round.
    assert_eq!(seen.first().unwrap(), "3");
    assert_eq!(seen.last().unwrap(), "3", "the cycle wraps");
    for choice in RETRY_CHOICES {
        assert!(
            seen.contains(&choice.to_string()),
            "{choice} never appeared in {seen:?}"
        );
    }
}

#[test]
fn temperature_cycles_from_default_through_the_offered_values() {
    let seen = cycle_values(
        SessionSettings::default(),
        SettingKey::Temperature,
        TEMPERATURE_CHOICES.len(),
    );
    assert_eq!(
        seen,
        vec!["default", "0.0", "0.3", "0.5", "0.7", "1.0", "default"],
        "one decimal place, and `default` sends none"
    );
}

#[test]
fn a_value_the_menu_does_not_offer_cycles_back_into_the_list() {
    // An ALTER_ZERO_TEMPERATURE=0.42 override (or a hand-edited file) is shown
    // faithfully, but one press rejoins the offered cycle rather than wedging.
    let mut s = SessionSettings {
        temperature: Some(0.42),
        error_retry: 7,
        ..SessionSettings::default()
    };
    assert_eq!(s.value_text(SettingKey::Temperature, MANUAL), "0.42");
    assert_eq!(s.value_text(SettingKey::ErrorRetry, MANUAL), "7");
    s.cycle(SettingKey::Temperature);
    s.cycle(SettingKey::ErrorRetry);
    assert_eq!(s.temperature, TEMPERATURE_CHOICES[0]);
    assert_eq!(s.error_retry, RETRY_CHOICES[0]);
}

#[test]
fn the_permission_row_reads_the_mode_it_is_given_and_never_stores_one() {
    // The posture lives on `App` (Shift+Tab owns it) — the menu is a second door
    // onto that one state, so cycling here is a no-op and the caller routes
    // the change through Action::SetPermissionMode instead.
    let mut s = SessionSettings::default();
    assert_eq!(
        s.value_text(SettingKey::PermissionMode, Some(PermissionMode::Auto)),
        "auto"
    );
    assert!(
        !s.cycle(SettingKey::PermissionMode),
        "the pure blob has no mode to move"
    );
}

#[test]
fn the_permission_row_is_unavailable_with_no_gate() {
    // ALTER_ZERO_PERMISSIONS=0 runs with no gate at all: App carries no mode,
    // so the row says so rather than pretending `manual` is in force.
    let s = SessionSettings::default();
    assert!(!s.is_available(SettingKey::PermissionMode, None));
    assert_eq!(
        s.value_text(SettingKey::PermissionMode, None),
        UNAVAILABLE_LABEL
    );
    assert!(
        s.is_available(SettingKey::PermissionMode, MANUAL),
        "with a gate it is an ordinary row"
    );
}

#[test]
fn an_unavailable_checkpoint_row_says_so_whatever_is_stored() {
    // The stored preference stays on (it applies again in a project the
    // feature can serve), but nothing here can act on it, so the row says
    // that and not `on`.
    let s = SessionSettings {
        checkpoints: true,
        availability: SettingAvailability {
            checkpoints: false,
            hooks: true,
            skills: true,
            mcp: true,
            native_tools: true,
            imagegen: true,
            images: true,
            terminal_title: true,
            telemetry: true,
            update_check: true,
            announcements: true,
        },
        ..SessionSettings::default()
    };
    assert!(s.checkpoints, "the preference survives");
    assert_eq!(
        s.value_text(SettingKey::Checkpoints, MANUAL),
        UNAVAILABLE_LABEL
    );
}

#[test]
fn an_unavailable_setting_says_so_and_refuses_to_cycle() {
    // No git / no config home / a cwd checkpoints refuse: the row is honest
    // about it rather than pretending the toggle does something.
    let mut s = SessionSettings {
        checkpoints: true,
        availability: SettingAvailability {
            checkpoints: false,
            hooks: true,
            skills: true,
            mcp: true,
            native_tools: true,
            imagegen: true,
            images: true,
            terminal_title: true,
            telemetry: true,
            update_check: true,
            announcements: true,
        },
        ..SessionSettings::default()
    };
    assert!(!s.is_available(SettingKey::Checkpoints, MANUAL));
    assert_eq!(
        s.value_text(SettingKey::Checkpoints, MANUAL),
        UNAVAILABLE_LABEL
    );
    assert!(!s.cycle(SettingKey::Checkpoints));
    assert!(s.checkpoints, "the stored preference is left untouched");
    assert!(
        !s.checkpoints_active(),
        "the host's verdict wins over the preference"
    );
    // Every other row is unaffected.
    assert!(s.is_available(SettingKey::Tools, MANUAL));
    assert!(s.cycle(SettingKey::Tools));
}

#[test]
fn checkpoints_are_active_only_when_both_the_knob_and_the_host_agree() {
    let mut s = SessionSettings::default();
    assert!(!s.checkpoints_active(), "off until turned on");
    s.cycle(SettingKey::Checkpoints);
    assert!(s.checkpoints_active(), "the user turned them on");
    s.availability.checkpoints = false;
    assert!(!s.checkpoints_active(), "…but the host has the last word");
}

#[test]
fn json_round_trips_every_changed_value() {
    // Every knob settings.json owns. The per-user rows live elsewhere
    // (telemetry.json, update.json, tips.json — docs/config/per-directory-state.md)
    // and their own tests pin that they never reach this file.
    let mut s = SessionSettings::default();
    for key in SettingKey::ALL.iter().filter(|k| {
        !matches!(
            k,
            SettingKey::Telemetry
                | SettingKey::UpdateCheck
                | SettingKey::Tips
                | SettingKey::Announcements
        )
    }) {
        s.cycle(*key);
    }
    let restored = SessionSettings::parse(&s.to_json());
    assert_eq!(restored, s);
}

#[test]
fn defaults_stay_off_the_wire_and_a_partial_file_still_loads() {
    // Only what the user changed is written — the file reads as a diff from
    // the defaults, and an old/partial one fills the rest in.
    let json = SessionSettings::default().to_json();
    assert_eq!(
        json.trim(),
        "{}",
        "an untouched session writes nothing: {json}"
    );

    let one = SessionSettings {
        hide_thinking: false,
        ..SessionSettings::default()
    };
    let json = one.to_json();
    assert!(json.contains("hide_thinking"), "{json}");
    assert!(
        !json.contains("tools"),
        "unchanged fields are skipped: {json}"
    );

    let restored = SessionSettings::parse(r#"{"error_retry":10}"#);
    assert_eq!(restored.error_retry, 10);
    assert!(restored.tools, "the rest take their defaults");
}

#[test]
fn parse_of_garbage_or_unknown_keys_degrades_to_the_defaults() {
    // A corrupt or future file must never block startup (llm::Settings' posture).
    assert_eq!(SessionSettings::parse(""), SessionSettings::default());
    assert_eq!(
        SessionSettings::parse("not json at all"),
        SessionSettings::default()
    );
    let forward = SessionSettings::parse(r#"{"tools":false,"warp_drive":true}"#);
    assert!(!forward.tools, "the keys it knows still apply");
}

#[test]
fn copy_value_moves_exactly_one_setting_and_never_the_environment() {
    // The write path's whole point: an `ALTER_ZERO_*` override merged over the
    // file at startup must not be persisted when the user changes something
    // else. The boundary keeps the file's own blob and moves across only the
    // key that was cycled.
    let saved = SessionSettings::default();
    // What the session is running: the user cycled the retry count, and the
    // environment forced tools off and checkpoints on for this run only.
    let live = SessionSettings {
        error_retry: 10,
        tools: false,
        checkpoints: true,
        ..SessionSettings::default()
    };
    let mut file = saved;
    file.copy_value(SettingKey::ErrorRetry, &live);
    assert_eq!(file.error_retry, 10, "the cycled key is saved");
    assert!(file.tools, "the env override did not stick");
    assert!(!file.checkpoints, "…nor this one");
    // Cycling that row too *does* persist it — an explicit choice outranks the
    // override for later runs.
    file.copy_value(SettingKey::Tools, &live);
    assert!(!file.tools);
    // The posture isn't ours; it lives in permissions.json.
    let mut untouched = SessionSettings::default();
    untouched.copy_value(SettingKey::PermissionMode, &live);
    assert_eq!(untouched, SessionSettings::default());
}

#[test]
fn availability_is_never_persisted() {
    // It is a fact about the host, re-derived every run — writing it would let
    // one bad session teach the file a lie.
    let s = SessionSettings {
        availability: SettingAvailability {
            checkpoints: false,
            hooks: true,
            skills: true,
            mcp: true,
            native_tools: true,
            imagegen: true,
            images: true,
            terminal_title: true,
            telemetry: true,
            update_check: true,
            announcements: true,
        },
        ..SessionSettings::default()
    };
    assert!(!s.to_json().contains("availability"), "{}", s.to_json());
    assert!(
        SessionSettings::parse(r#"{"availability":{"checkpoints":false}}"#)
            .availability
            .checkpoints,
        "a stale file can't disable a capable host"
    );
}

#[test]
fn skills_are_not_offered_with_tools_off() {
    // The `skill` tool rides the tool set, so `/settings` → Tools = false
    // withdraws it — and the `<system-reminder>` listing has to go with it.
    // A context that advertises a tool the request never carries is a dead
    // end the model will spend a round hunting for (`docs/extensions/skills.md`).
    let mut s = SessionSettings {
        availability: SettingAvailability {
            checkpoints: true,
            hooks: true,
            skills: true,
            mcp: true,
            native_tools: true,
            imagegen: true,
            images: true,
            terminal_title: true,
            telemetry: true,
            update_check: true,
            announcements: true,
        },
        ..SessionSettings::default()
    };
    assert!(
        s.skills_active() && s.skills_offered(),
        "both on by default"
    );
    s.tools = false;
    assert!(
        s.skills_active(),
        "the Skills row keeps its own value — Tools is a separate knob"
    );
    assert!(!s.skills_offered(), "…but nothing is offered");
    // And with no skill installed there is nothing to offer either way.
    s.tools = true;
    s.availability.skills = false;
    assert!(!s.skills_offered());
}

// ===== per-directory settings (docs/config/per-directory-state.md) =====

#[test]
fn a_pre_directory_file_seeds_every_directory_that_has_no_entry() {
    // The old flat file is the new file's top level: what it says applies to
    // every directory until that directory changes something of its own.
    let file = SettingsFile::parse(r#"{"error_retry": 5, "hide_thinking": false}"#);
    let a = file.settings_for("/a");
    assert_eq!(a.error_retry, 5);
    assert!(!a.hide_thinking);
    assert!(a.tools, "the rest take their defaults");
    assert!(file.projects.is_empty());
    assert_eq!(file.seed, a);
}

#[test]
fn a_directory_entry_outranks_the_seed_and_is_a_whole_blob() {
    // An entry is a diff from the DEFAULTS like the seed itself — never a layer
    // over the seed, which the diff format could not express (a `true` left
    // at its default is indistinguishable from one deliberately chosen).
    let file = SettingsFile::parse(r#"{"error_retry": 5, "projects": {"/a": {"tools": false}}}"#);
    let a = file.settings_for("/a");
    assert!(!a.tools);
    assert_eq!(
        a.error_retry, 3,
        "the entry says nothing about retries: the default"
    );
    let b = file.settings_for("/b");
    assert!(b.tools);
    assert_eq!(b.error_retry, 5, "no entry: the seed");
}

#[test]
fn record_value_moves_one_key_onto_the_directory_entry_seeded_from_the_file() {
    // The write path: take this directory's entry (else the seed), move across
    // only the key the user cycled — never the environment's overrides — and
    // keep it as the directory's own. The seed is never rewritten.
    let mut file = SettingsFile::parse(r#"{"error_retry": 5}"#);
    let live = SessionSettings {
        error_retry: 5,
        hide_thinking: false,
        tools: false, // an ALTER_ZERO_TOOLS=0 override, this run only
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::HideThinking, &live);
    let a = file.settings_for("/a");
    assert!(!a.hide_thinking, "the cycled key is saved");
    assert_eq!(
        a.error_retry, 5,
        "the seed's value came along into the entry"
    );
    assert!(a.tools, "the env override did not stick");
    assert_eq!(file.seed.error_retry, 5);
    assert!(file.seed.hide_thinking, "the seed is never rewritten");
    assert!(
        file.settings_for("/b").hide_thinking,
        "another directory is untouched"
    );
    // A second cycle in the same directory builds on its own entry.
    let live = SessionSettings {
        error_retry: 10,
        hide_thinking: false,
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::ErrorRetry, &live);
    let a = file.settings_for("/a");
    assert_eq!(a.error_retry, 10);
    assert!(!a.hide_thinking);
}

#[test]
fn an_entry_is_kept_even_when_it_returns_to_the_defaults() {
    // Dropping it would let the seed back in: a directory that cycled Error
    // retry from the file's 5 back to 3 has chosen 3.
    let mut file = SettingsFile::parse(r#"{"error_retry": 5}"#);
    file.record_value("/a", SettingKey::ErrorRetry, &SessionSettings::default());
    assert_eq!(file.settings_for("/a").error_retry, 3);
    let json = file.to_json();
    assert!(json.contains("\"/a\""), "{json}");
    assert_eq!(SettingsFile::parse(&json).settings_for("/a").error_retry, 3);
}

#[test]
fn settings_file_round_trips_and_an_empty_one_is_the_old_shape() {
    let mut file = SettingsFile::default();
    assert_eq!(file.to_json().trim(), "{}");
    file.record_value(
        "/home/u/a",
        SettingKey::Tools,
        &SessionSettings {
            tools: false,
            ..SessionSettings::default()
        },
    );
    file.record_value(
        "/home/u/b",
        SettingKey::Checkpoints,
        &SessionSettings {
            checkpoints: true,
            ..SessionSettings::default()
        },
    );
    let json = file.to_json();
    assert!(json.contains("\"projects\""), "{json}");
    let back = SettingsFile::parse(&json);
    assert_eq!(back, file);
    assert!(!back.settings_for("/home/u/a").tools);
    assert!(back.settings_for("/home/u/b").checkpoints);
    assert!(
        back.settings_for("/home/u/c").tools,
        "a third directory: the defaults"
    );
    // A corrupt or empty file must never block startup.
    assert_eq!(SettingsFile::parse(""), SettingsFile::default());
    assert_eq!(SettingsFile::parse("not json"), SettingsFile::default());
    // The seed survives beside the entries, byte-for-byte in meaning.
    let legacy = SettingsFile::parse(r#"{"auto_compact": false}"#);
    let mut legacy_plus = legacy.clone();
    legacy_plus.record_value("/x", SettingKey::Tools, &SessionSettings::default());
    let back = SettingsFile::parse(&legacy_plus.to_json());
    assert!(!back.seed.auto_compact);
    assert!(
        !back.settings_for("/y").auto_compact,
        "still seeds the next directory"
    );
}

// ===== the Telemetry row (docs/distribution/telemetry.md) =====

#[test]
fn the_telemetry_row_is_last_cycles_and_needs_a_config_home() {
    // Opt-out: on until turned off, and the last row so nothing above it
    // moves. Without a config home there is nowhere to keep an install id, so
    // the row reads unavailable like every knob the host can't serve.
    let mut s = SessionSettings::default();
    assert!(s.telemetry, "on by default");
    assert!(s.telemetry_active());
    assert_eq!(SettingKey::ALL.last(), Some(&SettingKey::Telemetry));
    assert_eq!(s.value_text(SettingKey::Telemetry, MANUAL), "on");
    assert!(s.cycle(SettingKey::Telemetry));
    assert!(!s.telemetry && !s.telemetry_active());
    assert_eq!(s.value_text(SettingKey::Telemetry, MANUAL), "off");
    assert!(s.cycle(SettingKey::Telemetry));
    assert!(s.telemetry, "a boolean: back on");
    s.availability.telemetry = false;
    assert!(!s.is_available(SettingKey::Telemetry, MANUAL));
    assert!(!s.telemetry_active(), "a stored yes the host can't honour");
    assert_eq!(
        s.value_text(SettingKey::Telemetry, MANUAL),
        UNAVAILABLE_LABEL,
        "the effective value, not the stored one"
    );
    assert!(!s.cycle(SettingKey::Telemetry), "unavailable rows refuse");
    assert!(s.telemetry, "…and leave the value alone");
}

#[test]
fn telemetry_never_reaches_settings_json() {
    // It is a user preference, not a project's (docs/config/per-directory-state.md):
    // it lives in telemetry.json beside the install id. So the blob never
    // serializes it, a settings.json that names it is ignored, and
    // `copy_value` never moves it — the PermissionMode pattern.
    let off = SessionSettings {
        telemetry: false,
        ..SessionSettings::default()
    };
    assert_eq!(off.to_json().trim(), "{}", "not written");
    assert!(
        SessionSettings::parse(r#"{"telemetry": false}"#).telemetry,
        "not read"
    );
    let mut file = SessionSettings::default();
    file.copy_value(SettingKey::Telemetry, &off);
    assert!(file.telemetry, "not this file's to record");
    assert_eq!(file, SessionSettings::default());
}

// ===== the Update check row (docs/distribution/update.md) =====

#[test]
fn the_update_check_row_sits_above_telemetry_cycles_and_needs_a_config_home() {
    // Opt-out like telemetry, and its neighbour: the two per-user rows close
    // the menu, Telemetry last so nothing above it moves. Without a config
    // home there is nowhere to remember the day a check ran, so the row
    // reads unavailable like every knob the host can't serve.
    let mut s = SessionSettings::default();
    assert!(s.update_check, "on by default");
    assert!(s.update_check_active());
    let all = SettingKey::ALL;
    assert_eq!(all[all.len() - 2], SettingKey::UpdateCheck);
    assert_eq!(all.last(), Some(&SettingKey::Telemetry));
    assert_eq!(s.value_text(SettingKey::UpdateCheck, MANUAL), "on");
    assert!(s.cycle(SettingKey::UpdateCheck));
    assert!(!s.update_check && !s.update_check_active());
    assert_eq!(s.value_text(SettingKey::UpdateCheck, MANUAL), "off");
    assert!(s.cycle(SettingKey::UpdateCheck));
    assert!(s.update_check, "a boolean: back on");
    s.availability.update_check = false;
    assert!(!s.is_available(SettingKey::UpdateCheck, MANUAL));
    assert!(
        !s.update_check_active(),
        "a stored yes the host can't honour"
    );
    assert_eq!(
        s.value_text(SettingKey::UpdateCheck, MANUAL),
        UNAVAILABLE_LABEL
    );
    assert!(!s.cycle(SettingKey::UpdateCheck), "unavailable rows refuse");
    assert!(s.update_check, "…and leave the value alone");
    assert!(
        SettingKey::UpdateCheck.description().contains("release"),
        "the description says what is checked"
    );
}

#[test]
fn the_update_check_never_reaches_settings_json() {
    // A user preference, not a project's: it lives in update.json. So the
    // blob never serializes it, a settings.json that names it is ignored,
    // and `copy_value` never moves it — the Telemetry pattern.
    let off = SessionSettings {
        update_check: false,
        ..SessionSettings::default()
    };
    assert_eq!(off.to_json().trim(), "{}", "not written");
    assert!(
        SessionSettings::parse(r#"{"update_check": false}"#).update_check,
        "not read"
    );
    let mut file = SessionSettings::default();
    file.copy_value(SettingKey::UpdateCheck, &off);
    assert!(file.update_check, "not this file's to record");
    assert_eq!(file, SessionSettings::default());
}

// ===== the Announcements row (docs/distribution/announcements.md) =====

#[test]
fn the_announcements_row_is_on_and_joins_the_per_user_rows_above_the_rest() {
    let mut s = SessionSettings::default();
    assert!(s.announcements && s.announcements_active(), "on by default");
    let all = SettingKey::ALL;
    assert_eq!(all[all.len() - 4], SettingKey::Announcements);
    assert!(SettingKey::Announcements.per_user());
    assert!(s.cycle(SettingKey::Announcements));
    assert!(!s.announcements_active());
    assert_eq!(s.value_text(SettingKey::Announcements, MANUAL), "off");
    assert!(s.cycle(SettingKey::Announcements));
    s.availability.announcements = false;
    assert!(!s.announcements_active(), "a yes the host can't honour");
    assert_eq!(
        s.value_text(SettingKey::Announcements, MANUAL),
        UNAVAILABLE_LABEL
    );
}

#[test]
fn turning_telemetry_off_turns_announcements_off_with_it() {
    // Off means the collector is never asked for anything, not even for what
    // it would say (`TELEMETRY.md`). The row's own choice survives it.
    let mut s = SessionSettings::default();
    assert!(s.cycle(SettingKey::Telemetry));
    assert!(!s.announcements_active());
    assert!(!s.is_available(SettingKey::Announcements, MANUAL));
    assert!(!s.cycle(SettingKey::Announcements), "nothing to turn on");
    assert!(s.cycle(SettingKey::Telemetry));
    assert!(s.announcements_active());
}

#[test]
fn the_announcements_switch_never_reaches_settings_json() {
    // The user's, not a project's: announcements.json (the Telemetry pattern).
    let off = SessionSettings {
        announcements: false,
        ..SessionSettings::default()
    };
    assert_eq!(off.to_json().trim(), "{}", "not written");
    assert!(
        SessionSettings::parse(r#"{"announcements": false}"#).announcements,
        "not read"
    );
    let mut file = SessionSettings::default();
    file.copy_value(SettingKey::Announcements, &off);
    assert!(file.announcements, "not this file's to record");
}

// ===== the Show tips row (docs/screen/tips.md) =====

#[test]
fn the_show_tips_row_is_on_by_default_and_cycles_anywhere() {
    // Claude Code's `spinnerTipsEnabled`: on until turned off. It needs
    // nothing from the host — no config home, no gate — so it is never
    // unavailable (without a config home the choice simply isn't saved).
    let mut s = SessionSettings::default();
    assert!(s.tips, "on by default");
    assert_eq!(SettingKey::Tips.label(), "Show tips");
    assert!(
        SettingKey::Tips.description().contains("tip"),
        "the description says what the row shows"
    );
    assert!(s.is_available(SettingKey::Tips, MANUAL));
    assert!(s.is_available(SettingKey::Tips, None), "with no gate too");
    assert_eq!(s.value_text(SettingKey::Tips, MANUAL), "on");
    assert!(s.cycle(SettingKey::Tips));
    assert!(!s.tips);
    assert_eq!(s.value_text(SettingKey::Tips, MANUAL), "off");
    assert!(s.cycle(SettingKey::Tips));
    assert!(s.tips, "a boolean: back on");
}

#[test]
fn the_show_tips_row_joins_the_per_user_rows_at_the_foot_of_the_menu() {
    // The rows that persist per user sit together, the two that were there
    // first unmoved beneath it.
    let all = SettingKey::ALL;
    assert_eq!(
        &all[all.len() - 3..],
        &[
            SettingKey::Tips,
            SettingKey::UpdateCheck,
            SettingKey::Telemetry
        ]
    );
}

#[test]
fn show_tips_never_reaches_settings_json() {
    // Whether you want tips is yours, not a project's: the switch lives in
    // tips.json beside the walk's position. So the blob never serializes
    // it, a settings.json that names it is ignored, and `copy_value` never
    // moves it — the Telemetry pattern.
    let off = SessionSettings {
        tips: false,
        ..SessionSettings::default()
    };
    assert_eq!(off.to_json().trim(), "{}", "not written");
    assert!(
        SessionSettings::parse(r#"{"tips": false}"#).tips,
        "not read"
    );
    let mut file = SessionSettings::default();
    file.copy_value(SettingKey::Tips, &off);
    assert!(file.tips, "not this file's to record");
    assert_eq!(file, SessionSettings::default());
}

#[test]
fn ask_timeout_defaults_to_ten_minutes_and_cycles_the_offered_waits() {
    // How long a question waits on an idle user before the agent goes on
    // without an answer (docs/tools/ask.md). `never` is the far end of the waits.
    let s = SessionSettings::default();
    assert_eq!(
        s.ask_timeout(),
        Some(crate::ask::DEFAULT_ASK_TIMEOUT),
        "ten minutes by default"
    );
    let seen = cycle_values(s, SettingKey::AskTimeout, ASK_TIMEOUT_CHOICES.len());
    assert_eq!(seen, ["10m", "20m", "30m", "1h", "never", "5m", "10m"]);
}

#[test]
fn an_ask_timeout_of_never_stops_the_clock() {
    let s = SessionSettings {
        ask_timeout_secs: 0,
        ..SessionSettings::default()
    };
    assert_eq!(s.ask_timeout(), None, "no clock runs at all");
    assert_eq!(s.value_text(SettingKey::AskTimeout, MANUAL), "never");
}

#[test]
fn an_ask_timeout_the_menu_does_not_offer_reads_whole_and_cycles_back_in() {
    // `ALTER_ZERO_ASK_TIMEOUT_SECS=90` sets a wait the menu never lists: it
    // still reads as the limit it is, and a cycle joins the list at its start.
    let mut s = SessionSettings {
        ask_timeout_secs: 90,
        ..SessionSettings::default()
    };
    assert_eq!(s.ask_timeout(), Some(std::time::Duration::from_secs(90)));
    assert_eq!(s.value_text(SettingKey::AskTimeout, MANUAL), "1m 30s");
    assert!(s.cycle(SettingKey::AskTimeout));
    assert_eq!(s.ask_timeout_secs, ASK_TIMEOUT_CHOICES[0]);
}

#[test]
fn the_ask_timeout_persists_per_directory_and_its_override_never_sticks() {
    // The environment's wait (a smoke run's 3 s) rides the live blob only;
    // cycling another row must not write it, cycling this one does.
    let live = SessionSettings {
        ask_timeout_secs: 3,
        error_retry: 10,
        ..SessionSettings::default()
    };
    let mut file = SessionSettings::default();
    file.copy_value(SettingKey::ErrorRetry, &live);
    assert_eq!(
        file.ask_timeout(),
        Some(crate::ask::DEFAULT_ASK_TIMEOUT),
        "the override did not stick"
    );
    file.copy_value(SettingKey::AskTimeout, &live);
    assert_eq!(file.ask_timeout_secs, 3, "cycling the row records it");
    let json = file.to_json();
    assert!(json.contains("\"ask_timeout_secs\": 3"), "{json}");
    assert_eq!(SessionSettings::parse(&json), file);
}

#[test]
fn the_ask_timeout_row_follows_max_tool_calls() {
    // Both say how a turn runs while nobody watches it.
    let all = SettingKey::ALL;
    let at = all
        .iter()
        .position(|k| *k == SettingKey::AskTimeout)
        .expect("listed");
    assert_eq!(all[at - 1], SettingKey::MaxToolCalls);
}

// ===== the Animate mascot row (docs/screen/mascot-animation.md) =====

#[test]
fn the_mascot_animates_until_a_directory_turns_it_off() {
    // The banner mascot blinks and moves while the conversation is empty.
    // Motion on an idle screen is not for everyone, so it is a row: on until
    // turned off, needing nothing from the host, and — like every default —
    // off the wire until it changes.
    let s = SessionSettings::default();
    assert!(s.animate_mascot, "on by default");
    assert_eq!(SettingKey::AnimateMascot.label(), "Animate mascot");
    assert_eq!(s.value_text(SettingKey::AnimateMascot, MANUAL), "on");
    assert!(s.is_available(SettingKey::AnimateMascot, MANUAL));
    assert!(
        s.is_available(SettingKey::AnimateMascot, None),
        "with no gate too"
    );
    assert_eq!(s.to_json().trim(), "{}");
    let mut off = s;
    assert!(off.cycle(SettingKey::AnimateMascot));
    assert!(!off.animate_mascot);
    assert_eq!(off.value_text(SettingKey::AnimateMascot, MANUAL), "off");
    let json = off.to_json();
    assert!(json.contains("\"animate_mascot\": false"), "{json}");
    assert_eq!(SessionSettings::parse(&json), off);
    assert!(off.cycle(SettingKey::AnimateMascot));
    assert!(off.animate_mascot, "a boolean: back on");
}

#[test]
fn the_animate_mascot_row_follows_the_rows_about_pictures() {
    // Thinking, tool cells, pictures, then the banner: the rows that decide
    // what the screen shows read together, ahead of the ones about requests.
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(
        at(SettingKey::AnimateMascot),
        at(SettingKey::AutoResizeImages) + 1
    );
    assert_eq!(
        at(SettingKey::ThreadTitle),
        at(SettingKey::AnimateMascot) + 1
    );
}

#[test]
fn the_animate_mascot_description_says_when_it_moves() {
    // The search matches descriptions, so the row is found by what it does —
    // and its description stays clear of the words other rows are found by.
    let description = SettingKey::AnimateMascot.description().to_lowercase();
    for word in ["banner", "blink", "nap", "empty"] {
        assert!(description.contains(word), "{word:?} in {description:?}");
    }
    for taken in [
        "image", "retry", "hook", "telem", "update", "tip", "mcp", "tool", "skill",
    ] {
        assert!(!description.contains(taken), "{taken:?} in {description:?}");
    }
}

#[test]
fn a_cycled_animate_mascot_row_is_what_the_directory_records() {
    let mut file = SettingsFile::default();
    let live = SessionSettings {
        animate_mascot: false,
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::AnimateMascot, &live);
    assert!(
        !file.settings_for("/a").animate_mascot,
        "the cycled key is saved"
    );
    assert!(
        file.settings_for("/b").animate_mascot,
        "another directory keeps the default"
    );
}

// ===== the Thread title row (docs/screen/thread-title.md) =====

#[test]
fn a_conversation_is_titled_until_a_directory_turns_it_off() {
    // After every message the model is asked for the conversation's title.
    // That is a request per message, so it is a row: on until turned off,
    // needing nothing from the host — the offline demo titles too — and,
    // like every default, off the wire until it changes.
    let s = SessionSettings::default();
    assert!(s.thread_title, "on by default");
    assert_eq!(SettingKey::ThreadTitle.label(), "Thread title");
    assert_eq!(s.value_text(SettingKey::ThreadTitle, MANUAL), "on");
    assert!(s.is_available(SettingKey::ThreadTitle, MANUAL));
    assert!(
        s.is_available(SettingKey::ThreadTitle, None),
        "with no gate too"
    );
    assert_eq!(s.to_json().trim(), "{}");
    let mut off = s;
    assert!(off.cycle(SettingKey::ThreadTitle));
    assert!(!off.thread_title);
    assert_eq!(off.value_text(SettingKey::ThreadTitle, MANUAL), "off");
    let json = off.to_json();
    assert!(json.contains("\"thread_title\": false"), "{json}");
    assert_eq!(SessionSettings::parse(&json), off);
    assert!(off.cycle(SettingKey::ThreadTitle));
    assert!(off.thread_title, "a boolean: back on");
}

#[test]
fn the_thread_title_description_says_what_names_the_conversation() {
    // The search matches descriptions, so the row is found by what it does —
    // and its description stays clear of the words other rows are found by.
    let description = SettingKey::ThreadTitle.description().to_lowercase();
    for word in ["name", "conversation", "message"] {
        assert!(description.contains(word), "{word:?} in {description:?}");
    }
    for taken in [
        "image", "retry", "hook", "telem", "update", "tip", "mcp", "tool", "skill", "banner",
    ] {
        assert!(!description.contains(taken), "{taken:?} in {description:?}");
    }
}

#[test]
fn a_cycled_thread_title_row_is_what_the_directory_records() {
    let mut file = SettingsFile::default();
    let live = SessionSettings {
        thread_title: false,
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::ThreadTitle, &live);
    assert!(
        !file.settings_for("/a").thread_title,
        "the cycled key is saved"
    );
    assert!(
        file.settings_for("/b").thread_title,
        "another directory keeps the default"
    );
}

// ===== the Auto recap row (docs/slash-commands/recap.md) =====

#[test]
fn a_conversation_is_recapped_five_minutes_into_an_absence_by_default() {
    // One request once its user has been gone a while, so how long that is
    // is theirs to say, with never at the far end as Ask timeout has it. The
    // row needs nothing from the host and is off the wire until it changes.
    // It sits by the other thing done to a conversation unasked.
    let s = SessionSettings::default();
    assert_eq!(s.auto_recap(), Some(crate::recap::DEFAULT_AUTO_RECAP));
    assert_eq!(s.value_text(SettingKey::AutoRecap, MANUAL), "5m");
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(at(SettingKey::AutoRecap), at(SettingKey::AutoCompact) + 1);
    assert_eq!(SettingKey::AutoRecap.label(), "Auto recap");
    assert!(s.is_available(SettingKey::AutoRecap, None));
    assert_eq!(s.to_json().trim(), "{}");
    let seen = cycle_values(s, SettingKey::AutoRecap, AUTO_RECAP_CHOICES.len());
    assert_eq!(seen, ["5m", "10m", "30m", "1h", "never", "5m"]);
}

#[test]
fn an_auto_recap_of_never_waits_for_nothing() {
    let s = SessionSettings {
        auto_recap_secs: 0,
        ..SessionSettings::default()
    };
    assert_eq!(s.auto_recap(), None, "no wait runs at all");
    assert_eq!(s.value_text(SettingKey::AutoRecap, MANUAL), "never");
    let json = s.to_json();
    assert!(json.contains("\"auto_recap_secs\": 0"), "{json}");
    assert_eq!(SessionSettings::parse(&json), s);
}

#[test]
fn an_auto_recap_the_menu_does_not_offer_reads_whole_and_cycles_back_in() {
    // `ALTER_ZERO_AUTO_RECAP_SECS=90`, as the smoke suite sits a second out.
    let mut s = SessionSettings {
        auto_recap_secs: 90,
        ..SessionSettings::default()
    };
    assert_eq!(s.auto_recap(), Some(std::time::Duration::from_secs(90)));
    assert_eq!(s.value_text(SettingKey::AutoRecap, MANUAL), "1m 30s");
    assert!(s.cycle(SettingKey::AutoRecap));
    assert_eq!(s.auto_recap_secs, AUTO_RECAP_CHOICES[0]);
}

#[test]
fn the_auto_recap_description_says_what_it_waits_for() {
    let description = SettingKey::AutoRecap.description().to_lowercase();
    for word in ["recap", "conversation", "away", "any key"] {
        assert!(description.contains(word), "{word:?} in {description:?}");
    }
    // The search matches descriptions, so it keeps clear of the words other
    // rows are found by.
    for taken in [
        "image",
        "retry",
        "hook",
        "telem",
        "update",
        "tip",
        "mcp",
        "tool",
        "skill",
        "title",
        "verbose",
        "checkpoint",
        "question",
    ] {
        assert!(!description.contains(taken), "{taken:?} in {description:?}");
    }
}

#[test]
fn a_cycled_auto_recap_row_is_what_the_directory_records() {
    let mut file = SettingsFile::default();
    let live = SessionSettings {
        auto_recap_secs: 0,
        ..SessionSettings::default()
    };
    file.record_value("/a", SettingKey::AutoRecap, &live);
    assert_eq!(
        file.settings_for("/a").auto_recap(),
        None,
        "the cycled key is saved"
    );
    assert_eq!(
        file.settings_for("/b").auto_recap(),
        Some(crate::recap::DEFAULT_AUTO_RECAP),
        "another directory keeps the default"
    );
}

// ===== the Prompt suggestions row (docs/input/prompt-suggestion.md) =====

#[test]
fn the_prompt_suggestions_row_is_on_by_default_beside_the_recaps() {
    // The two ask the model about the conversation once a turn is over, and
    // need nothing of the host.
    let s = SessionSettings::default();
    assert!(s.prompt_suggestions);
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(
        at(SettingKey::PromptSuggestions),
        at(SettingKey::AutoRecap) + 1
    );
    assert_eq!(SettingKey::PromptSuggestions.label(), "Prompt suggestions");
    assert!(s.is_available(SettingKey::PromptSuggestions, None));
    assert_eq!(strip(&s, SettingKey::PromptSuggestions), "[on]* off");
    let description = SettingKey::PromptSuggestions.description();
    for word in ["next message", "input box", "tab"] {
        assert!(description.contains(word), "{word:?} in {description:?}");
    }
}

#[test]
fn a_cycled_prompt_suggestions_row_is_what_the_directory_records() {
    let mut live = SessionSettings::default();
    assert!(live.cycle(SettingKey::PromptSuggestions));
    let mut file = SettingsFile::default();
    file.record_value("/a", SettingKey::PromptSuggestions, &live);
    let json = file.to_json();
    assert!(json.contains(r#""prompt_suggestions": false"#), "{json}");
    assert!(
        !SettingsFile::parse(&json)
            .settings_for("/a")
            .prompt_suggestions
    );
    assert!(
        SettingsFile::parse(&json)
            .settings_for("/b")
            .prompt_suggestions
    );
}

// ===== the Terminal title row (docs/screen/terminal-title.md) =====

#[test]
fn the_terminal_title_row_follows_thread_title_and_cycles_through_three_modes() {
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    let key = SettingKey::TerminalTitle;
    assert_eq!(at(key), at(SettingKey::ThreadTitle) + 1);
    assert_eq!(key.label(), "Terminal title");
    assert_eq!(
        cycle_values(SessionSettings::default(), key, 3),
        ["thread + project", "thread only", "off", "thread + project"]
    );
}

#[test]
fn a_terminal_without_a_title_writer_keeps_its_saved_preference() {
    let mut s = SessionSettings {
        availability: SettingAvailability {
            terminal_title: false,
            ..SettingAvailability::default()
        },
        terminal_title: TerminalTitleMode::Thread,
        ..SessionSettings::default()
    };
    let key = SettingKey::TerminalTitle;
    assert!(!s.is_available(key, MANUAL));
    assert_eq!(s.value_text(key, MANUAL), UNAVAILABLE_LABEL);
    assert!(!s.cycle(key));
    assert_eq!(s.terminal_title, TerminalTitleMode::Thread);
    assert!(s.is_available(SettingKey::ThreadTitle, MANUAL));
    let next = SessionSettings::parse(&s.to_json());
    assert_eq!(next.value_text(key, MANUAL), "thread only");
}

#[test]
fn the_terminal_title_mode_stays_local_to_the_directory_that_cycled_it() {
    // Changing Thread title must not save a run's Terminal title override.
    let key = SettingKey::TerminalTitle;
    let mut file = SettingsFile::default();
    let mut live = SessionSettings {
        terminal_title: TerminalTitleMode::Thread,
        ..SessionSettings::default()
    };
    assert!(live.cycle(SettingKey::ThreadTitle));
    file.record_value("/a", SettingKey::ThreadTitle, &live);
    assert!(!file.to_json().contains("terminal_title"));
    for saved in [Some("off"), None, Some("thread")] {
        assert!(live.cycle(key));
        file.record_value("/a", key, &live);
        let json = file.to_json();
        match saved {
            Some(value) => assert!(json.contains(&format!(r#""terminal_title": "{value}""#))),
            None => assert!(!json.contains("terminal_title")),
        }
        let parsed = SettingsFile::parse(&json);
        assert_eq!(parsed.settings_for("/a"), live);
        assert_eq!(parsed.settings_for("/b"), SessionSettings::default());
    }
}

// ===== image generation (docs/tools/imagegen.md) =====

#[test]
fn image_generation_is_on_until_a_directory_turns_it_off() {
    // With a ChatGPT sign-in the tool is offered by default; turning it off
    // is what the directory's entry records.
    let s = SessionSettings::default();
    assert!(s.imagegen, "on by default");
    assert!(s.imagegen_active());
    assert_eq!(s.value_text(SettingKey::ImageGen, MANUAL), "on");
    assert_eq!(s.to_json().trim(), "{}", "the default writes nothing");
    let mut off = s;
    assert!(off.cycle(SettingKey::ImageGen));
    assert!(!off.imagegen_active());
    let json = off.to_json();
    assert!(json.contains("\"imagegen\": false"), "{json}");
    assert_eq!(SessionSettings::parse(&json), off);
}

#[test]
fn the_image_generation_row_follows_mcp_and_names_the_sign_in() {
    let at = |key| SettingKey::ALL.iter().position(|k| *k == key).unwrap();
    assert_eq!(at(SettingKey::ImageGen), at(SettingKey::Mcp) + 1);
    assert_eq!(SettingKey::ImageGen.label(), "Image generation");
    let description = SettingKey::ImageGen.description();
    assert!(description.contains("ChatGPT"), "{description}");
}

#[test]
fn image_generation_without_a_chatgpt_sign_in_is_unavailable_and_keeps_its_preference() {
    // No sign-in: no tool to offer, so the row says so and refuses, and the
    // stored preference survives for a session that has one.
    let mut s = SessionSettings::default();
    s.availability.imagegen = false;
    assert!(!s.is_available(SettingKey::ImageGen, MANUAL));
    assert!(!s.imagegen_active());
    assert_eq!(
        s.value_text(SettingKey::ImageGen, MANUAL),
        UNAVAILABLE_LABEL
    );
    assert!(!s.cycle(SettingKey::ImageGen));
    assert!(s.imagegen);
}

#[test]
fn a_row_that_can_be_unavailable_says_why_and_no_other_does() {
    // The page puts the reason where the row's values would be, and the
    // toast ends on it (docs/config/settings.md *Unavailable settings*).
    let s = SessionSettings {
        availability: SettingAvailability {
            checkpoints: false,
            hooks: false,
            skills: false,
            mcp: false,
            native_tools: false,
            imagegen: false,
            images: false,
            terminal_title: false,
            telemetry: false,
            update_check: false,
            announcements: false,
        },
        ..SessionSettings::default()
    };
    for &key in SettingKey::ALL {
        let reason = key.unavailable_reason();
        assert_eq!(
            reason.is_some(),
            !s.is_available(key, None),
            "{key:?}: {reason:?}"
        );
        assert!(
            reason.is_none_or(|reason| !reason.is_empty() && !reason.ends_with('.')),
            "{key:?}: a clause, not a sentence: {reason:?}"
        );
    }
}

#[test]
fn a_reason_names_what_would_make_the_row_available() {
    // Where that is something the user can do.
    for (key, fix) in [
        (SettingKey::ImageGen, "/login"),
        (SettingKey::Hooks, "hooks.json"),
        (SettingKey::Skills, "/skills"),
        (SettingKey::Mcp, "/mcp"),
        (SettingKey::ToolSearch, "/mcp"),
        (SettingKey::PermissionMode, "ALTER_ZERO_PERMISSIONS"),
        (SettingKey::Telemetry, "DO_NOT_TRACK"),
        (SettingKey::UpdateCheck, "ALTER_ZERO_UPDATE_CHECK"),
        (SettingKey::Announcements, "ALTER_ZERO_ANNOUNCEMENTS"),
        (SettingKey::Announcements, "Telemetry"),
    ] {
        let reason = key.unavailable_reason().expect("a reason");
        assert!(reason.contains(fix), "{key:?}: {reason}");
    }
}

#[test]
fn a_refused_change_names_the_row_and_why() {
    assert_eq!(
        SettingKey::ImageGen.refusal(),
        "Can't change Image generation: \
         it needs a ChatGPT sign-in (/login, then Sign in with an account)"
    );
}

#[test]
fn image_generation_rides_the_tools_switch() {
    // The `skills_offered` rule: the tool rides the tool set, so Tools off
    // withdraws it without rewriting the row's own value.
    let s = SessionSettings {
        tools: false,
        ..SessionSettings::default()
    };
    assert!(s.imagegen_active());
    assert!(!s.imagegen_offered());
    assert!(SessionSettings::default().imagegen_offered());
}

#[test]
fn a_cycled_image_generation_row_is_what_the_directory_records() {
    let live = SessionSettings {
        imagegen: false,
        error_retry: 10,
        ..SessionSettings::default()
    };
    let mut file = SettingsFile::default();
    file.record_value("/a", SettingKey::ErrorRetry, &live);
    assert!(
        file.settings_for("/a").imagegen,
        "a run's override never sticks"
    );
    file.record_value("/a", SettingKey::ImageGen, &live);
    assert!(!file.settings_for("/a").imagegen, "the cycled key is saved");
    assert!(file.settings_for("/b").imagegen);
}

// ===== the values a row offers (docs/config/settings.md *The shape*) =====

/// What `key` offers in `s`, the value in force in brackets and the default
/// one starred.
fn strip(s: &SessionSettings, key: SettingKey) -> String {
    s.choices(key, MANUAL)
        .into_iter()
        .map(|choice| {
            let text = if choice.current {
                format!("[{}]", choice.text)
            } else {
                choice.text
            };
            if choice.default {
                format!("{text}*")
            } else {
                text
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_row_offers_its_values_in_order_with_the_one_in_force_and_the_default() {
    let mut s = SessionSettings::default();
    for (key, values) in [
        (SettingKey::HideThinking, "[on]* off"),
        (SettingKey::Verbose, "on [off]*"),
        (SettingKey::ImageWidth, "60 80 [120]*"),
        (
            SettingKey::TerminalTitle,
            "[thread + project]* thread only off",
        ),
        // The posture the session runs in, which is not the blob's to keep.
        (SettingKey::PermissionMode, "[manual] edit auto* master"),
        (SettingKey::AskTimeout, "5m [10m]* 20m 30m 1h never"),
        (SettingKey::ErrorRetry, "0 1 2 [3]* 5 10"),
        (SettingKey::Temperature, "[default]* 0.0 0.3 0.5 0.7 1.0"),
        (SettingKey::AutoRecap, "[5m]* 10m 30m 1h never"),
        (SettingKey::ToolSearch, "[auto]* on off"),
    ] {
        assert_eq!(strip(&s, key), values, "{key:?}");
    }
    // A change moves the value in force and never the default.
    assert!(s.cycle(SettingKey::HideThinking));
    assert!(s.cycle(SettingKey::ImageWidth));
    assert_eq!(strip(&s, SettingKey::HideThinking), "on* [off]");
    assert_eq!(strip(&s, SettingKey::ImageWidth), "[60] 80 120*");
}

#[test]
fn every_row_offers_distinct_values_with_one_in_force() {
    let s = SessionSettings::default();
    for &key in SettingKey::ALL {
        let choices = s.choices(key, MANUAL);
        let count = |keep: fn(&SettingChoice) -> bool| choices.iter().filter(|c| keep(c)).count();
        assert!(choices.len() > 1, "{key:?} has something to change to");
        assert_eq!(count(|c| c.current), 1, "{key:?}: {choices:?}");
        assert_eq!(count(|c| c.default), 1, "{key:?}: {choices:?}");
        let mut texts: Vec<&str> = choices.iter().map(|c| c.text.as_str()).collect();
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), choices.len(), "{key:?}: {choices:?}");
    }
}

#[test]
fn the_cycle_walks_the_values_in_the_order_the_row_offers_them() {
    // Enter's cycle and the strip on screen are one list, so the lit value
    // moves right with every press and comes back round at the end.
    let s = SessionSettings::default();
    for &key in SettingKey::ALL {
        if key == SettingKey::PermissionMode {
            continue;
        }
        let choices = s.choices(key, MANUAL);
        let at = choices.iter().position(|c| c.current).expect("in force");
        let expected: Vec<&str> = choices
            .iter()
            .cycle()
            .skip(at)
            .take(choices.len() + 1)
            .map(|c| c.text.as_str())
            .collect();
        assert_eq!(cycle_values(s, key, choices.len()), expected, "{key:?}");
    }
    // Shift+Tab's cycle is the permission row's strip.
    for (i, mode) in PermissionMode::ALL.iter().enumerate() {
        let next = PermissionMode::ALL[(i + 1) % PermissionMode::ALL.len()];
        assert_eq!(mode.cycled(), next);
    }
}

#[test]
fn a_value_the_menu_does_not_offer_leads_the_row_as_the_one_in_force() {
    // `ALTER_ZERO_TEMPERATURE=0.42`, `ALTER_ZERO_ASK_TIMEOUT_SECS=90`: the
    // session runs on it, so the strip shows it, ahead of the ones it
    // offers and where → and Enter leave it for the first of them.
    let s = SessionSettings {
        temperature: Some(0.42),
        ask_timeout_secs: 90,
        ..SessionSettings::default()
    };
    assert_eq!(
        strip(&s, SettingKey::Temperature),
        "[0.42] default* 0.0 0.3 0.5 0.7 1.0"
    );
    assert_eq!(
        strip(&s, SettingKey::AskTimeout),
        "[1m 30s] 5m 10m* 20m 30m 1h never"
    );
}

#[test]
fn a_temperature_close_to_one_the_row_offers_is_still_its_own() {
    // `ALTER_ZERO_TEMPERATURE=0.99` is what every request carries, so the row
    // can't light the 1.0 it offers, nor move from there as if it were at it.
    for (temperature, text) in [(0.99, "0.99"), (0.31, "0.31"), (0.04, "0.04")] {
        let s = SessionSettings {
            temperature: Some(temperature),
            ..SessionSettings::default()
        };
        assert_eq!(
            strip(&s, SettingKey::Temperature),
            format!("[{text}] default* 0.0 0.3 0.5 0.7 1.0")
        );
        let mut back = s;
        assert!(!back.step(SettingKey::Temperature, false), "{text} leads");
        assert_eq!(back.temperature, Some(temperature));
        let mut on = s;
        assert!(on.step(SettingKey::Temperature, true), "{text} has a next");
        assert_eq!(on.temperature, TEMPERATURE_CHOICES[0], "from {text}");
        let mut round = s;
        assert!(round.cycle(SettingKey::Temperature));
        assert_eq!(round.temperature, TEMPERATURE_CHOICES[0], "from {text}");
    }
}

#[test]
fn no_two_values_of_a_row_read_alike() {
    // The row finds the value in force by the text it shows for it.
    fn read_apart(key: SettingKey, all: impl Iterator<Item = SessionSettings>) {
        let mut seen = std::collections::HashSet::new();
        for settings in all {
            let text = settings.value_text(key, MANUAL);
            assert!(seen.insert(text.clone()), "{key:?} reads {text:?} twice");
        }
    }
    let s = SessionSettings::default();
    read_apart(
        SettingKey::ImageWidth,
        (0..=300).map(|image_width| SessionSettings { image_width, ..s }),
    );
    read_apart(
        SettingKey::MaxToolCalls,
        (0..=300).map(|max_tool_calls| SessionSettings {
            max_tool_calls,
            ..s
        }),
    );
    read_apart(
        SettingKey::AskTimeout,
        (0..=7_300).map(|ask_timeout_secs| SessionSettings {
            ask_timeout_secs,
            ..s
        }),
    );
    read_apart(
        SettingKey::AutoRecap,
        (0..=7_300).map(|auto_recap_secs| SessionSettings {
            auto_recap_secs,
            ..s
        }),
    );
    read_apart(
        SettingKey::ErrorRetry,
        (0..=300).map(|error_retry| SessionSettings { error_retry, ..s }),
    );
    let hundredths = (0..=200_u8).map(|n| Some(f32::from(n) / 100.0));
    read_apart(
        SettingKey::Temperature,
        std::iter::once(None)
            .chain(hundredths)
            .map(|temperature| SessionSettings { temperature, ..s }),
    );
}

#[test]
fn a_step_moves_one_value_either_way_and_stops_at_the_ends() {
    let mut s = SessionSettings::default();
    assert!(s.step(SettingKey::ErrorRetry, false));
    assert_eq!(s.error_retry, 2, "back from 3");
    for expected in [3, 5, 10] {
        assert!(s.step(SettingKey::ErrorRetry, true));
        assert_eq!(s.error_retry, expected);
    }
    assert!(!s.step(SettingKey::ErrorRetry, true), "nothing past 10");
    assert_eq!(s.error_retry, 10, "…and it does not wrap to 0");
    // A switch has two places, on before off.
    assert!(!s.step(SettingKey::HideThinking, false), "on is its first");
    assert!(s.hide_thinking);
    assert!(s.step(SettingKey::HideThinking, true));
    assert!(!s.hide_thinking);
    assert!(!s.step(SettingKey::HideThinking, true), "off is its last");
    assert!(!s.hide_thinking);
}

#[test]
fn a_step_from_a_value_the_menu_does_not_offer_joins_the_row_at_its_front() {
    let mut s = SessionSettings {
        ask_timeout_secs: 90,
        ..SessionSettings::default()
    };
    assert!(!s.step(SettingKey::AskTimeout, false), "it leads the row");
    assert_eq!(s.ask_timeout_secs, 90);
    assert!(s.step(SettingKey::AskTimeout, true));
    assert_eq!(s.ask_timeout_secs, ASK_TIMEOUT_CHOICES[0]);
}

#[test]
fn a_row_that_cannot_change_offers_nothing_and_takes_no_step() {
    let mut s = SessionSettings::default();
    s.availability.mcp = false;
    assert_eq!(s.choices(SettingKey::Mcp, MANUAL), []);
    assert!(!s.step(SettingKey::Mcp, true));
    assert!(s.mcp, "the preference is untouched");
    assert_eq!(s.choices(SettingKey::PermissionMode, None), []);
    assert!(
        !s.step(SettingKey::PermissionMode, true),
        "the pure blob has no mode to move"
    );
}

// ===== the groups the rows are listed under =====

#[test]
fn the_rows_are_listed_group_by_group() {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for key in SettingKey::ALL {
        let heading = key.group().label();
        match groups.last_mut() {
            Some((last, rows)) if *last == heading => rows.push(key.label()),
            _ => groups.push((heading, vec![key.label()])),
        }
    }
    assert_eq!(
        groups,
        [
            (
                "Display",
                vec![
                    "Hide thinking",
                    "Verbose output",
                    "Show images",
                    "Image width",
                    "Auto-resize images",
                    "Animate mascot",
                    "Thread title",
                    "Terminal title",
                ]
            ),
            (
                "Agent",
                vec![
                    "Tools",
                    "Permission mode",
                    "Checkpoints",
                    "Max tool calls",
                    "Ask timeout",
                    "Error retry",
                    "Temperature",
                ]
            ),
            (
                "Context",
                vec![
                    "Auto compact",
                    "Auto recap",
                    "Prompt suggestions",
                    "Project docs"
                ]
            ),
            (
                "Extensions",
                vec!["Hooks", "Skills", "MCP", "Image generation", "Tool search"]
            ),
            (
                "App",
                vec!["Announcements", "Show tips", "Update check", "Telemetry"]
            ),
        ]
    );
}

#[test]
fn the_app_group_is_the_rows_that_are_the_users_own() {
    // The four kept per user (`announcements.json`, `tips.json`,
    // `update.json`, `telemetry.json`) hold in every directory; every other row is this directory's
    // (docs/config/per-directory-state.md), and the page says which.
    for key in SettingKey::ALL {
        let own = matches!(
            key,
            SettingKey::Announcements
                | SettingKey::Tips
                | SettingKey::UpdateCheck
                | SettingKey::Telemetry
        );
        assert_eq!(key.per_user(), own, "{key:?}");
        assert_eq!(key.group() == SettingGroup::App, own, "{key:?}");
    }
}
