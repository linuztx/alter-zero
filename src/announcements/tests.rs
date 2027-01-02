use super::*;

const TODAY: &str = "2027-01-02";

/// A feed of these items, as the collector serves it.
fn feed(items: &[&str]) -> String {
    format!(r#"{{"v":1,"announcements":[{}]}}"#, items.join(","))
}

/// The one announcement `item` reads as.
fn read(item: &str) -> Option<Announcement> {
    parse_feed(&feed(&[item])).expect("a feed").pop()
}

const POLL: &str = r#"{"id":"k3v9q2m7x1pd","kind":"poll","title":"What should we build next?",
    "options":["Voice input","Vim keys"],"other":true,"comment":true}"#;
const YES_NO: &str =
    r#"{"id":"aaaaaaaaaaaa","kind":"yes_no","title":"Vim keys?","options":["Yes","No"]}"#;

fn platform() -> Platform {
    Platform::new("0.26.0", "linux", "x86_64", Some("ubuntu"), Some("24.04"))
}

// ===== the feed =====

#[test]
fn a_feed_reads_each_of_the_four_kinds() {
    let said = parse_feed(&feed(&[
        r#"{"id":"aaaaaaaaaaa1","kind":"note","title":"0.27 is out","body":"Two things.\nAnd more.","link":"https://alterzero.dev/news","comment":true}"#,
        YES_NO,
        POLL,
        r#"{"id":"aaaaaaaaaaa4","kind":"text","title":"What is missing?","systems":["macos"],"min_version":"0.20.0","max_version":"0.26.0","closes_on":"2027-01-09"}"#,
    ]))
    .expect("a feed");
    let kinds: Vec<AnnouncementKind> = said.iter().map(|one| one.kind).collect();
    use AnnouncementKind::{Note, Poll, Text, YesNo};
    assert_eq!(kinds, [Note, YesNo, Poll, Text]);

    assert_eq!(said[0].body, "Two things.\nAnd more.");
    assert_eq!(said[0].link.as_deref(), Some("https://alterzero.dev/news"));
    assert!(said[0].comment);
    assert_eq!(said[1].options, ["Yes", "No"]);
    assert_eq!(said[2].options, ["Voice input", "Vim keys"]);
    assert!(said[2].other && !said[2].multiple);
    assert_eq!(said[3].systems, ["macos"]);
    assert_eq!(said[3].closes_on.as_deref(), Some("2027-01-09"));
}

#[test]
fn what_this_version_cannot_draw_is_skipped_alone() {
    // A kind from a later version, and whatever is missing a part: an old
    // client shows the rest rather than a page that is wrong.
    let odd = [
        r#"{"id":"aaaaaaaaaaaa","kind":"survey","title":"A later kind"}"#,
        r#"{"id":"aaaaaaaaaaaa","kind":"note"}"#,
        r#"{"id":"aaaaaaaaaaaa","kind":"note","title":"  \n "}"#,
        r#"{"id":"../../etc","kind":"note","title":"Not an id"}"#,
        r#"{"id":"aaaaaaaaaaaa","kind":"poll","title":"One answer","options":["Only"]}"#,
        r#"{"id":"aaaaaaaaaaaa","kind":"poll","title":"Nine","options":["1","2","3","4","5","6","7","8","9"]}"#,
        r#"{"id":"aaaaaaaaaaaa","kind":"poll","title":"An empty answer","options":["Yes"," "]}"#,
        r#""not an object""#,
        "{\"id\":7}",
    ];
    for item in odd {
        assert_eq!(read(item), None, "{item}");
        let said = parse_feed(&feed(&[item, YES_NO])).expect("a feed");
        assert_eq!(said.len(), 1, "{item}");
    }
}

#[test]
fn a_body_that_is_no_feed_is_not_an_empty_one() {
    // A hotel's sign-in page answers 200 too, and must not wipe what is known.
    for body in [
        "",
        "<html>Sign in</html>",
        "[]",
        "{}",
        r#"{"v":1}"#,
        r#"{"v":2,"announcements":[]}"#,
    ] {
        assert_eq!(parse_feed(body), None, "{body:?}");
    }
    assert_eq!(parse_feed(&feed(&[])), Some(Vec::new()));
}

#[test]
fn what_it_says_is_safe_to_draw() {
    let said = read(
        r#"{"id":"aaaaaaaaaaaa","kind":"poll","title":"Hi\u001b[31m \n there\u202e",
            "body":"One\u0007\r\n\n\n\n  two \u2066three","options":["A\tb","C\u001b]0;x\u0007"]}"#,
    )
    .expect("readable");
    assert_eq!(said.title, "Hi [31m there");
    assert_eq!(said.body, "One\n\ntwo three");
    assert_eq!(said.options, ["A b", "C ]0;x"]);
}

#[test]
fn nothing_it_says_is_longer_than_a_page_takes() {
    let long = "é".repeat(3000);
    let said = read(&format!(
        r#"{{"id":"aaaaaaaaaaaa","kind":"poll","title":"{long}","body":"{long}","options":["{long}","b"]}}"#
    ))
    .expect("readable");
    assert_eq!(said.title.chars().count(), TITLE_MAX);
    assert_eq!(said.body.chars().count(), BODY_MAX);
    assert_eq!(said.options[0].chars().count(), OPTION_MAX);
    let many: Vec<String> = (0..30)
        .map(|n| format!(r#"{{"id":"aaaaaaaaaa{n:02}","kind":"note","title":"t"}}"#))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(parse_feed(&feed(&many)).expect("a feed").len(), FEED_MAX);
}

#[test]
fn a_link_is_a_whole_https_address_or_the_announcement_goes() {
    // An address that hides where it leads is worse than no announcement.
    for link in [
        "http://alterzero.dev",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://alterzero.dev@evil.example",
        "https://",
        "alterzero.dev",
    ] {
        let item = format!(r#"{{"id":"aaaaaaaaaaaa","kind":"note","title":"t","link":"{link}"}}"#);
        assert_eq!(read(&item), None, "{link}");
    }
    let long = format!(
        r#"{{"id":"aaaaaaaaaaaa","kind":"note","title":"t","link":"https://a.dev/{}"}}"#,
        "x".repeat(LINK_MAX)
    );
    assert_eq!(read(&long), None);
    // Shown as it opens: a look-alike host says so in its punycode.
    let look_alike = read(
        r#"{"id":"aaaaaaaaaaaa","kind":"note","title":"t","link":"https://\u0430lterzero.dev"}"#,
    )
    .expect("readable");
    assert_eq!(
        look_alike.link.as_deref(),
        Some("https://xn--lterzero-06g.dev/")
    );
}

#[test]
fn a_part_its_kind_has_no_use_for_is_dropped() {
    let note = read(
        r#"{"id":"aaaaaaaaaaaa","kind":"note","title":"t","options":["a","b"],"multiple":true,"other":true}"#,
    )
    .expect("readable");
    assert!(note.options.is_empty() && !note.multiple && !note.other);
    let words = read(r#"{"id":"aaaaaaaaaaaa","kind":"text","title":"t","comment":true}"#)
        .expect("readable");
    assert!(!words.comment, "its answer is words already");
    let yes_no = read(
        r#"{"id":"aaaaaaaaaaaa","kind":"yes_no","title":"t","options":["Maybe"],"other":true}"#,
    )
    .expect("readable");
    assert_eq!(yes_no.options, ["Yes", "No"], "y and n are the keys");
    assert!(!yes_no.other);
}

// ===== who one is for =====

#[test]
fn one_is_for_the_systems_and_the_versions_it_names() {
    let mut said = read(YES_NO).expect("readable");
    assert!(said.is_for("linux", "0.26.0"));
    assert!(said.is_for("freebsd", "0.1.0-dev"));
    said.systems = vec!["macos".into(), "windows".into()];
    assert!(said.is_for("windows", "0.26.0") && !said.is_for("linux", "0.26.0"));
    said.systems.clear();
    said.min_version = Some("0.9.0".into());
    said.max_version = Some("0.26.0".into());
    assert!(said.is_for("linux", "0.9.0") && said.is_for("linux", "0.26.0"));
    assert!(!said.is_for("linux", "0.8.9") && !said.is_for("linux", "0.26.1"));
    assert!(said.is_for("linux", "0.26.0-rc.1"), "semver's order");
    assert!(
        !said.is_for("linux", "a build"),
        "a version nobody can place is outside every bound"
    );
}

#[test]
fn one_is_over_the_day_after_its_last() {
    let mut said = read(YES_NO).expect("readable");
    assert!(said.is_open(TODAY), "no last day");
    said.closes_on = Some(TODAY.into());
    assert!(said.is_open(TODAY));
    assert!(!said.is_open("2027-01-03"));
    let odd = read(r#"{"id":"aaaaaaaaaaaa","kind":"note","title":"t","closes_on":"soon"}"#)
        .expect("readable");
    assert_eq!(odd.closes_on, None);
}

#[test]
fn a_day_reads_as_a_month_and_a_number() {
    assert_eq!(day_label("2027-01-09"), "Jan 9");
    assert_eq!(day_label("2027-12-31"), "Dec 31");
    assert_eq!(day_label("whenever"), "whenever");
}

// ===== the file =====

fn with_live(items: &[&str]) -> AnnouncementsFile {
    let mut file = AnnouncementsFile::default();
    file.receive(parse_feed(&feed(items)).expect("a feed"), TODAY, "0.26.0");
    file
}

#[test]
fn the_file_round_trips_with_every_field_written() {
    let mut file = with_live(&[POLL, YES_NO]);
    file.enabled = false;
    file.record_shown("k3v9q2m7x1pd", TODAY);
    file.response_or_mint("k3v9q2m7x1pd", [0xab; RESPONSE_ID_BYTES]);
    file.answer("k3v9q2m7x1pd", &[1, 2], "hjkl");
    file.settle("aaaaaaaaaaaa", Outcome::Skipped);
    let json = file.to_json();
    for key in [
        "enabled",
        "last_check_day",
        "last_check_version",
        "live",
        "records",
    ] {
        assert!(json.contains(&format!("\"{key}\"")), "{key}: {json}");
    }
    assert_eq!(AnnouncementsFile::parse(&json), file);
    let fresh = AnnouncementsFile::default();
    assert!(fresh.enabled && fresh.live.is_empty() && fresh.records.is_empty());
    assert_eq!(AnnouncementsFile::parse(&fresh.to_json()), fresh);
}

#[test]
fn a_file_that_does_not_read_is_a_fresh_one() {
    for text in ["", "{", "[]", r#"{"enabled":"maybe"}"#] {
        assert_eq!(
            AnnouncementsFile::parse(text),
            AnnouncementsFile::default(),
            "{text:?}"
        );
    }
}

#[test]
fn one_unreadable_entry_never_turns_announcements_back_on() {
    // What a later version wrote, read by this one: the switch is the user's.
    let file = AnnouncementsFile::parse(&format!(
        r#"{{"enabled":false,"live":[{{"id":"aaaaaaaaaaaa","kind":"survey","title":"t"}},{YES_NO}],
            "records":[{{"id":"aaaaaaaaaaaa","outcome":"postponed"}},{{"id":"bbbbbbbbbbbb","outcome":"read"}}]}}"#
    ));
    assert!(!file.enabled);
    assert_eq!(file.live.len(), 1);
    assert_eq!(file.records.len(), 1);
    assert_eq!(
        file.record("bbbbbbbbbbbb").expect("kept").outcome,
        Some(Outcome::Read)
    );
}

#[test]
fn what_the_file_kept_is_held_to_the_same_rules_as_the_feed() {
    let file = AnnouncementsFile::parse(
        r#"{"live":[{"id":"aaaaaaaaaaaa","kind":"note","title":"a\u001b[2Jb","link":"http://x.dev"},
                    {"id":"aaaaaaaaaaaa","kind":"note","title":"a\u001b[2Jb"}]}"#,
    );
    assert_eq!(file.live.len(), 1);
    assert_eq!(file.live[0].title, "a [2Jb");
}

#[test]
fn a_check_is_due_once_a_day_and_once_more_after_an_update() {
    let mut file = AnnouncementsFile::default();
    assert!(file.should_check(TODAY, "0.26.0"));
    file.receive(Vec::new(), TODAY, "0.26.0");
    assert!(!file.should_check(TODAY, "0.26.0"));
    assert!(file.should_check(TODAY, "0.27.0"), "one may be for it");
    assert!(file.should_check("2027-01-03", "0.26.0"));
}

#[test]
fn a_new_feed_takes_the_old_ones_place_and_forgets_no_answer() {
    let mut file = with_live(&[POLL]);
    file.answer("k3v9q2m7x1pd", &[0], "");
    file.receive(
        parse_feed(&feed(&[YES_NO])).expect("a feed"),
        "2027-01-03",
        "0.26.0",
    );
    let live: Vec<&str> = file.live.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(live, ["aaaaaaaaaaaa"]);
    // Reopened a week later, it isn't asked again.
    assert_eq!(
        file.record("k3v9q2m7x1pd").expect("kept").outcome,
        Some(Outcome::Answered)
    );
}

#[test]
fn records_are_kept_to_a_number_the_live_ones_first() {
    let mut file = with_live(&[YES_NO]);
    file.settle("aaaaaaaaaaaa", Outcome::Skipped);
    for n in 0..(RECORDS_MAX + 20) {
        file.settle(&format!("b{n:011}"), Outcome::Read);
    }
    file.receive(file.live.clone(), "2027-01-03", "0.26.0");
    assert_eq!(file.records.len(), RECORDS_MAX);
    assert!(file.record("aaaaaaaaaaaa").is_some(), "live, so kept");
    assert!(file.record("b00000000000").is_none(), "the oldest go");
    assert!(file.record(&format!("b{:011}", RECORDS_MAX + 19)).is_some());
}

#[test]
fn a_line_is_up_on_three_days_and_no_more() {
    let mut file = with_live(&[YES_NO]);
    let id = "aaaaaaaaaaaa";
    assert!(file.line_due(id, TODAY));
    file.record_shown(id, TODAY);
    file.record_shown(id, TODAY);
    assert_eq!(
        file.record(id).expect("kept").shown,
        [TODAY],
        "a day counts once"
    );
    file.record_shown(id, "2027-01-05");
    file.record_shown(id, "2027-01-08");
    assert!(
        file.line_due(id, "2027-01-08"),
        "the third day is still one"
    );
    assert!(!file.line_due(id, "2027-01-09"));
    file.record_shown(id, "2027-01-09");
    assert_eq!(file.record(id).expect("kept").shown.len(), SHOWN_DAYS_MAX);
}

#[test]
fn a_line_is_over_once_the_user_has_dealt_with_it() {
    for outcome in [Outcome::Answered, Outcome::Skipped, Outcome::Read] {
        let mut file = with_live(&[YES_NO]);
        file.settle("aaaaaaaaaaaa", outcome);
        assert!(!file.line_due("aaaaaaaaaaaa", TODAY), "{outcome:?}");
    }
}

#[test]
fn an_answer_stays_an_answer() {
    let mut file = with_live(&[POLL]);
    file.answer("k3v9q2m7x1pd", &[1], "first");
    // Opened again and left.
    file.settle("k3v9q2m7x1pd", Outcome::Skipped);
    let record = file.record("k3v9q2m7x1pd").expect("kept");
    assert_eq!(record.outcome, Some(Outcome::Answered));
    assert_eq!(
        (record.choices.as_slice(), record.text.as_str()),
        (&[1][..], "first")
    );
    file.answer("k3v9q2m7x1pd", &[0], "");
    let record = file.record("k3v9q2m7x1pd").expect("kept");
    assert_eq!(
        (record.choices.as_slice(), record.text.as_str()),
        (&[0][..], "")
    );
}

#[test]
fn a_change_is_the_same_wherever_it_is_applied() {
    // The app applies it to the copy it reads, the boundary to the file.
    let id = "aaaaaaaaaaaa".to_string();
    let mut file = with_live(&[YES_NO]);
    file.apply(&Change::Shown {
        id: id.clone(),
        day: TODAY.into(),
    });
    assert_eq!(file.record(&id).expect("a record").shown, [TODAY]);
    file.apply(&Change::Settled {
        id: id.clone(),
        outcome: Outcome::Skipped,
    });
    assert!(!file.is_waiting(&id));
    file.apply(&Change::Answered {
        id: id.clone(),
        choices: vec![1],
        text: "why not".into(),
    });
    let record = file.record(&id).expect("a record");
    assert_eq!(record.outcome, Some(Outcome::Answered));
    assert_eq!((&record.choices[..], &*record.text), (&[1][..], "why not"));
    file.apply(&Change::Closed { id: id.clone() });
    assert!(file.live.is_empty());
    assert!(file.record(&id).is_some(), "what was answered stays known");
}

#[test]
fn a_response_id_is_drawn_once_for_each_announcement() {
    let mut file = with_live(&[POLL, YES_NO]);
    let first = file.response_or_mint("k3v9q2m7x1pd", [0xab; RESPONSE_ID_BYTES]);
    assert_eq!(first, "ab".repeat(RESPONSE_ID_BYTES));
    // A try that failed, sent again, is the same answer rather than another.
    assert_eq!(
        file.response_or_mint("k3v9q2m7x1pd", [1; RESPONSE_ID_BYTES]),
        first
    );
    assert_ne!(
        file.response_or_mint("aaaaaaaaaaaa", [1; RESPONSE_ID_BYTES]),
        first
    );
}

#[test]
fn one_the_collector_closed_is_gone() {
    let mut file = with_live(&[POLL, YES_NO]);
    file.close("k3v9q2m7x1pd");
    assert_eq!(file.live.len(), 1);
}

// ===== the answer =====

#[test]
fn an_answer_carries_these_fields_and_no_install_id() {
    let answer = Answer::new("k3v9q2m7x1pd", &"5b".repeat(16), &[1], " hjkl ", platform());
    assert_eq!(
        answer.to_json(),
        format!(
            r#"{{"v":1,"announcement":"k3v9q2m7x1pd","response":"{}","choices":[1],"text":"hjkl","version":"0.26.0","os":"linux","arch":"x86_64","distro":"ubuntu","os_version":"24.04"}}"#,
            "5b".repeat(16)
        )
    );
    let bare = Answer::new(
        "k3v9q2m7x1pd",
        &"5b".repeat(16),
        &[],
        "words",
        Platform::new("0.26.0", "windows", "x86_64", None, None),
    );
    let json: serde_json::Value = serde_json::from_str(&bare.to_json()).expect("json");
    let keys: Vec<&str> = json
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "v",
            "announcement",
            "response",
            "text",
            "version",
            "os",
            "arch"
        ],
        "nothing empty is sent"
    );
}

#[test]
fn the_collector_answers_in_statuses() {
    assert_eq!(answer_verdict(204), Ok(()));
    assert_eq!(answer_verdict(200), Ok(()));
    for status in [404, 410] {
        assert_eq!(answer_verdict(status), Err(AnswerError::Closed), "{status}");
    }
    assert_eq!(answer_verdict(429), Err(AnswerError::Busy));
    for status in [302, 400, 413, 500, 503] {
        assert_eq!(
            answer_verdict(status),
            Err(AnswerError::Refused(status)),
            "{status}"
        );
    }
}

#[test]
fn every_failure_says_what_to_do() {
    assert_eq!(
        AnswerError::Busy.to_string(),
        "too many answers from this network, try again in a minute"
    );
    assert_eq!(AnswerError::Closed.to_string(), "it has closed");
    assert_eq!(
        AnswerError::Refused(503).to_string(),
        "the server answered 503"
    );
    assert_eq!(
        AnswerError::Unreachable.to_string(),
        "no connection to the server"
    );
}

// ===== where they live =====

#[test]
fn both_addresses_follow_the_pings() {
    let ping = crate::telemetry::DEFAULT_ENDPOINT;
    assert_eq!(
        feed_url(ping).as_deref(),
        Some("https://alter-zero-telemetry.linuztx.workers.dev/v1/announcements")
    );
    assert_eq!(
        answers_url("http://127.0.0.1:8788/v1/ping/").as_deref(),
        Some("http://127.0.0.1:8788/v1/answers")
    );
    // A collector of another shape has nothing to ask.
    for odd in ["http://127.0.0.1:8788/collect", "", "ping"] {
        assert_eq!(feed_url(odd), None, "{odd:?}");
        assert_eq!(answers_url(odd), None, "{odd:?}");
    }
}
