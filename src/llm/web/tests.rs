//! Offline contracts for the two native tools (docs/tools/web.md).
#[test]
fn shipped_file_uses_one_provider_and_bounds_both_operations() {
    let path = std::path::Path::new(file!())
        .parent()
        .unwrap()
        .join("../../../tools.toml");
    let text = std::fs::read_to_string(path).expect("shipped tools.toml");
    let defaults: toml::Value = toml::from_str(&text).unwrap();
    for tool in ["websearch", "webfetch"] {
        assert_eq!(defaults[tool]["providers"].as_array().unwrap().len(), 1);
        assert_eq!(defaults[tool]["providers"][0].as_str(), Some("keenable"));
        assert_eq!(defaults[tool]["timeout_seconds"].as_integer(), Some(30));
    }
    assert_eq!(defaults["websearch"]["max_results"].as_integer(), Some(5));
    assert_eq!(defaults["webfetch"]["max_urls"].as_integer(), Some(10));
    assert_eq!(defaults["webfetch"]["max_chars"].as_integer(), Some(20_000));
}

use super::config::Config;
use super::*;
use serde_json::json;

#[test]
fn overrides_preserve_unspecified_fields_and_order() {
    let config = Config::parse(
        "[webfetch]\nproviders=['tavily','keenable','jina']\n[websearch]\nmax_results=8",
    )
    .unwrap();
    assert_eq!(config.websearch.providers, [Provider::Keenable]);
    assert_eq!(config.websearch.max_results, 8);
    assert_eq!(config.webfetch.max_chars, 20000);
    assert_eq!(
        config.webfetch.providers,
        [Provider::Tavily, Provider::Keenable, Provider::Jina]
    );
    for bad in [
        "[we",
        "[search]",
        "[webfetch]\nendpoint='wrong'",
        "[websearch]\nproviders=['jina']",
        "[websearch]\nproviders=['typo']",
        "[webfetch]\nproviders=['exa','exa']",
        "[webfetch]\nproviders=[]",
        "[webfetch]\nmax_urls=11",
        "[websearch]\nmax_results=0",
        "[webfetch]\nmax_chars=0",
        "[websearch]\ntimeout_seconds=0",
        "[webfetch]\ntimeout_seconds=301",
        "[websearch]\nmax_results=51",
    ] {
        assert!(Config::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn only_the_config_home_is_read_and_errors_fail_closed() {
    let home = tempfile::tempdir().unwrap();
    let load = || WebSetup::load(Some(home.path()), Default::default(), |_| None);
    let file = home.path().join("tools.toml");
    assert_eq!(load().unwrap().config.webfetch.max_urls, 10);
    std::fs::write(&file, "").unwrap();
    assert_eq!(load().unwrap().config.websearch.max_results, 5);
    std::fs::write(&file, "[webfetch]\nmax_urls=2").unwrap();
    assert_eq!(load().unwrap().config.webfetch.max_urls, 2);
    std::fs::write(&file, "[webfetch]\napi_key='forbidden'").unwrap();
    let error = load().unwrap_err();
    assert!(
        error.contains("tools.toml") && !error.contains("forbidden"),
        "{error}"
    );
    assert_eq!(
        WebSetup::load(None, Default::default(), |_| None)
            .unwrap()
            .config
            .webfetch
            .max_urls,
        10
    );
}

#[test]
fn web_schemas_and_permission_bodies_agree_on_exact_inputs() {
    for (name, required, optional) in [
        ("websearch", "query", "max_results"),
        ("webfetch", "urls", "max_chars"),
    ] {
        let spec = spec(name);
        let schema = &spec["function"]["parameters"];
        assert_eq!(spec["function"]["name"], name);
        assert_eq!(schema["required"], json!([required]));
        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(schema["properties"].as_object().unwrap().len(), 2);
        assert_eq!(schema["properties"][optional]["minimum"], 1);
    }
    assert_eq!(
        permission_body("websearch", r#"{"query":"rust docs","max_results":3}"#).unwrap(),
        "rust docs"
    );
    assert_eq!(
        permission_body("webfetch", r#"{"urls":["https://a.org","https://b.org"]}"#).unwrap(),
        "https://a.org\nhttps://b.org"
    );
    for args in [
        json!({"query":" "}),
        json!({"query":"a","objective":"x"}),
        json!({"query":"a","max_results":51}),
        json!({"query":"a","max_results":0}),
        json!({"query":"<secret:TOKEN>"}),
        json!({"query":"foo\nbar"}),
    ] {
        assert!(
            permission_body("websearch", &args.to_string()).is_err(),
            "{args}"
        );
    }
    for args in [
        json!({"urls":[]}),
        json!({"urls":["https://a.org"],"prompt":"x"}),
        json!({"urls":["https://a.org"],"max_chars":0}),
        json!({"urls":["https://a.org"],"max_chars":100001}),
    ] {
        assert!(
            permission_body("webfetch", &args.to_string()).is_err(),
            "{args}"
        );
    }
}

#[test]
fn a_single_unsafe_target_blocks_the_batch_before_approval() {
    for url in [
        "file:///etc/passwd",
        "ftp://a.org/",
        "http://localhost.",
        "http://x.localhost",
        "http://internal",
        "http://10.0.0.2",
        "http://127.1",
        "http://0177.0.0.1",
        "http://0x7f000001",
        "http://100.100.100.200",
        "http://169.254.169.254/latest",
        "http://[::1]",
        "http://[::ffff:10.0.0.1]",
        "http://[fd00::1]",
        "http://[fe80::1]",
        "http://metadata.google.internal/",
        "https://user:password@a.org",
        "https://example.org/<secret:TOKEN>",
        "https://a.org?api_key=secret",
        "https://x.com\n.com",
    ] {
        let args = json!({"urls":["https://rust-lang.org",url]});
        assert!(
            permission_body("webfetch", &args.to_string()).is_err(),
            "{url}"
        );
    }
}

fn tools(overrides: &str) -> WebTools {
    let mut setup = WebSetup::load(None, Default::default(), |name| {
        (name == "KEENABLE_API_KEY").then(|| "secret-test-key".to_string())
    })
    .unwrap();
    setup.conversation.write().unwrap().id = Some("chat-123".into());
    setup.config = std::sync::Arc::new(Config::parse(overrides).unwrap());
    WebTools {
        setup,
        search: true,
        fetch: true,
    }
}

fn page(url: &str, text: &str) -> Page {
    Page {
        url: url.to_owned(),
        text: text.to_owned(),
        ..Page::default()
    }
}

#[test]
fn ordered_search_fallback_and_exact_recipient_list() {
    let tools = tools("[websearch]\nproviders=['keenable','exa','tavily']");
    assert_eq!(
        tools
            .describe("websearch", r#"{"query":"rust"}"#)
            .as_deref(),
        Some("keenable → exa → tavily")
    );
    assert_eq!(
        tools
            .describe("webfetch", r#"{"urls":["https://a.org"]}"#)
            .as_deref(),
        Some("keenable")
    );
    let mut attempts = Vec::new();
    let outcome = tools.execute(
        "websearch",
        r#"{"query":"rust","max_results":2}"#,
        &CancelToken::new(),
        |provider, op, deadline| {
            attempts.push((provider, deadline));
            assert!(matches!(
                op,
                Operation::Search {
                    query: "rust",
                    max_results: 2
                }
            ));
            if provider == Provider::Keenable {
                return Err(Failure::RateLimited(Some(30)));
            }
            let results = vec![
                Page {
                    title: Some("Rust".into()),
                    date: Some("2025-01-01".into()),
                    ..page("https://a.org", "secret-test-key")
                },
                page("https://a.org/", "dup"),
                page("https://b.org/", &"🚀".repeat(3000)),
                page("https://c.org/", "extra"),
            ];
            Ok(Reply {
                pages: results,
                failed: vec![],
            })
        },
    );
    assert_eq!(
        attempts,
        [
            (Provider::Keenable, attempts[0].1),
            (Provider::Exa, attempts[0].1)
        ]
    );
    let output = outcome.output;
    assert!(
        outcome.ok
            && output.starts_with("Found 2 results\n")
            && output.contains("2025-01-01")
            && output.contains("exa"),
        "{output}"
    );
    assert!(
        !output.contains("dup") && !output.contains("extra") && !output.contains("secret-test-key")
    );
    assert!(output.chars().count() < 2000);
}

#[test]
fn no_fallback_for_empty_results_policy_failures_or_cancellation() {
    let tools = tools("[websearch]\nproviders=['keenable','exa']");
    for failure in [
        None,
        Some(Failure::Rejected),
        Some(Failure::Auth),
        Some(Failure::InvalidResponse),
        Some(Failure::TooLarge),
        Some(Failure::Timeout),
        Some(Failure::Cancelled),
    ] {
        let result = tools.execute(
            "websearch",
            r#"{"query":"rust"}"#,
            &CancelToken::new(),
            |provider, op, _| {
                assert_eq!(provider, Provider::Keenable);
                assert!(matches!(op, Operation::Search { max_results: 5, .. }));
                failure.map_or_else(|| Ok(Reply::default()), Err)
            },
        );
        assert_eq!(result.ok, failure.is_none());
        assert_eq!(result.output.contains("No results found"), result.ok);
    }
    let token = CancelToken::new();
    let result = tools.execute(
        "websearch",
        r#"{"query":"rust"}"#,
        &token,
        |provider, _, _| {
            assert_eq!(provider, Provider::Keenable);
            token.cancel();
            Err(Failure::Temporary)
        },
    );
    assert!(!result.ok && result.output.contains("Interrupted"));
}

#[test]
fn fetch_deduplicates_and_budgets_across_successes_in_input_order() {
    let tools = tools("[webfetch]\nproviders=['keenable','parallel']");
    let args = json!({"urls":["https://a.org","https://b.org","https://a.org","https://c.org"],"max_chars":5});
    let output = tools.execute(
        "webfetch",
        &args.to_string(),
        &CancelToken::new(),
        |provider, op, _| {
            assert_eq!(provider, Provider::Keenable);
            let Operation::Fetch { urls, max_chars } = op else {
                panic!("not a fetch")
            };
            assert_eq!(urls, ["https://a.org", "https://b.org", "https://c.org"]);
            assert_eq!(max_chars, 5);
            Ok(Reply {
                pages: vec![
                    Page {
                        excerpt: true,
                        ..page("https://c.org/", "🌊🌊🌊🌊🌊🌊")
                    },
                    page("https://a.org", "ab"),
                ],
                failed: vec!["https://b.org".into()],
            })
        },
    );
    assert!(output.ok);
    let text = output.output;
    assert!(text.starts_with("Read 2 of 3 pages · 1 failed\n"), "{text}");
    assert!(
        text.find("a.org").unwrap() < text.find("b.org").unwrap()
            && text.find("b.org").unwrap() < text.find("c.org").unwrap()
    );
    assert_eq!(text.matches('🌊').count(), 3);
    assert!(text.contains("truncated") && text.contains("excerpt") && text.contains("ab"));
}

#[test]
fn only_transiently_failed_pages_pass_to_next_provider() {
    let tools = tools("[webfetch]\nproviders=['jina','exa']");
    let args = json!({"urls":["https://a.org","https://b.org","https://c.org"]});
    let mut attempts = Vec::new();
    let output = tools.execute(
        "webfetch",
        &args.to_string(),
        &CancelToken::new(),
        |provider, op, _| {
            let Operation::Fetch { urls, .. } = op else {
                unreachable!()
            };
            attempts.push((provider, urls.to_vec()));
            if provider == Provider::Jina && urls[0].contains("b.org") {
                return Err(Failure::Temporary);
            }
            Ok(Reply {
                pages: urls.iter().map(|url| page(url, "ok")).collect(),
                failed: vec![],
            })
        },
    );
    assert!(
        output.ok && output.output.contains("Read 3 pages"),
        "{output:?}"
    );
    assert_eq!(
        attempts.last(),
        Some(&(Provider::Exa, vec!["https://b.org".to_string()]))
    );
}

#[test]
fn switches_invalid_inputs_and_limits_precede_any_request() {
    let mut tools = tools("[webfetch]\nmax_urls=1");
    tools.search = false;
    assert!(tools.describe("websearch", r#"{"query":"rust"}"#).is_none());
    assert_eq!(tools.specs().len(), 1);
    for (name, args) in [
        ("websearch", json!({"query":"x"})),
        (
            "webfetch",
            json!({"urls":["https://a.org","https://b.org"]}),
        ),
        ("webfetch", json!({"urls":["http://localhost"]})),
        (
            "webfetch",
            json!({"urls":["https://a.org/secret-test-key"]}),
        ),
    ] {
        let result = tools.execute(name, &args.to_string(), &CancelToken::new(), |_, _, _| {
            panic!("unexpected request")
        });
        assert!(!result.ok);
    }
}

#[test]
fn sessions_follow_the_recorder_and_do_not_cross_providers() {
    let tools = tools("");
    let id = tools.session(Provider::Keenable).unwrap();
    assert_eq!(id.len(), 32);
    assert_ne!(id, tools.session(Provider::Parallel).unwrap());
    assert!(!id.contains("chat-123"));
    assert_eq!(id, tools.clone().session(Provider::Keenable).unwrap());
    tools.setup.conversation.write().unwrap().id = Some("different".into());
    assert_ne!(id, tools.session(Provider::Keenable).unwrap());
    tools.setup.conversation.write().unwrap().id = Some("chat-123".into());
    assert_eq!(id, tools.session(Provider::Keenable).unwrap());
}

#[test]
fn offline_examples_use_the_real_formatter() {
    assert!(demo_search().output.starts_with("Found 2 results\n"));
    let fetch = demo_fetch().output;
    assert!(
        fetch.starts_with("Read 1 page · 43 characters\n"),
        "{fetch}"
    );
    assert!(fetch.contains("URL: https://tokio.rs/tokio/tutorial"));
}

#[test]
fn a_reader_refusal_stops_the_chain_and_preserves_prior_pages() {
    let tools = tools("[webfetch]\nproviders=['jina','exa']");
    let args = json!({"urls":["https://a.org","https://b.org","https://c.org"]});
    let mut calls = 0;
    let outcome = tools.execute(
        "webfetch",
        &args.to_string(),
        &CancelToken::new(),
        |provider, _, _| {
            calls += 1;
            assert_eq!(provider, Provider::Jina);
            if calls == 1 {
                Ok(Reply {
                    pages: vec![page("https://a.org", "first page")],
                    failed: vec![],
                })
            } else {
                Err(Failure::Rejected)
            }
        },
    );
    assert_eq!(calls, 2);
    assert!(
        outcome.ok && outcome.output.contains("first page") && outcome.output.contains("2 failed"),
        "{outcome:?}"
    );
}

#[test]
fn protect_signed_urls_and_keys_that_control_character_removal_joins() {
    for url in [
        "https://a.org/?sig=pwd",
        "https://a.org/#access_token=pwd",
        "https://a.org/#id_token=pwd",
        "https://a.org/?%74oken=pwd",
    ] {
        assert!(public_url(url).is_none(), "{url}");
    }
}

#[test]
fn clean_before_masking_and_bound_metadata_before_keeping_it() {
    let mut result = page("https://a.org/", "secret-\x1btest-key");
    result.title = Some("x".repeat(10_000));
    tools("").clean(&mut result);
    assert!(!result.text.contains("secret-test-key"));
    assert!(result.title.as_ref().unwrap().capacity() <= 256);
}

#[test]
fn singular_page_counts_and_errors() {
    let call = |pages: Vec<Page>| {
        let mut pages = Some(pages);
        tools("").execute(
            "webfetch",
            r#"{"urls":["https://a.org"],"max_chars":1}"#,
            &CancelToken::new(),
            |_, _, _| {
                Ok(Reply {
                    pages: pages.take().unwrap(),
                    failed: vec![],
                })
            },
        )
    };
    assert!(
        call(vec![page("https://a.org", "abc")])
            .output
            .starts_with("Read 1 page · 1 character\n")
    );
    assert!(
        call(vec![])
            .output
            .starts_with("Fetch failed · 1 URL unavailable\n")
    );
}

#[cfg(unix)]
#[test]
fn a_device_is_not_an_empty_tools_file() {
    let home = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink("/dev/null", home.path().join("tools.toml")).unwrap();
    assert!(WebSetup::load(Some(home.path()), Default::default(), |_| None).is_err());
}

#[test]
fn no_credential_crosses_providers_even_when_it_is_escaped() {
    let setup = WebSetup::load(None, Default::default(), |name| Some(name.to_owned())).unwrap();
    for provider in [
        Provider::Keenable,
        Provider::Exa,
        Provider::Parallel,
        Provider::Tavily,
        Provider::Jina,
    ] {
        let name = format!("{}_API_KEY", provider.name().to_ascii_uppercase());
        assert_eq!(
            setup.keys[provider as usize].as_ref().unwrap().expose(),
            name
        );
        assert!(!format!("{setup:?}").contains(&name));
    }
    assert!(tools("").has_key("https://a.org/se%63ret-test-key"));
}

#[test]
fn a_missing_conversation_cannot_share_a_default_session_with_everyone() {
    let tools = tools("");
    tools.setup.conversation.write().unwrap().id = None;
    assert!(tools.session(Provider::Keenable).is_none());
}

#[test]
fn a_restricted_agent_cannot_prompt_for_a_guessed_tool_or_enable_a_disabled_one() {
    let mut web = tools("");
    web.fetch = false;
    let limited = web
        .clone()
        .for_agent(&crate::subagents::AgentTools::parse("Read, WebFetch"));
    assert_eq!(limited.describe(WEB_SEARCH, r#"{"query":"rust"}"#), None);
    assert_eq!(
        limited.describe(WEB_FETCH, r#"{"urls":["https://a.org"]}"#),
        None
    );
    assert!(limited.specs().is_empty());
    assert_eq!(
        web.describe(WEB_SEARCH, r#"{"query":"rust"}"#).as_deref(),
        Some("keenable")
    );
}

#[test]
fn only_runnable_web_calls_reach_hooks_and_the_classifier() {
    let mut web = tools("[webfetch]\nmax_urls=1");
    web.fetch = false;
    let query = r#"{"query":"rust"}"#;
    assert_eq!(precheck(Some(&web), "bash", "{}"), None);
    assert_eq!(precheck(Some(&web), WEB_SEARCH, query), None);
    assert_eq!(
        precheck(None, WEB_SEARCH, query).as_deref(),
        Some(UNAVAILABLE)
    );
    assert_eq!(
        precheck(Some(&web), WEB_FETCH, "{}").as_deref(),
        Some(UNAVAILABLE)
    );
    assert_eq!(
        precheck(Some(&web), WEB_SEARCH, r#"{"query":"secret-test-key"}"#).as_deref(),
        Some(PRIVATE)
    );
    web.fetch = true;
    assert!(
        precheck(
            Some(&web),
            WEB_FETCH,
            r#"{"urls":["https://a.org","https://b.org"]}"#
        )
        .unwrap()
        .contains("at most 1")
    );
}

#[test]
fn a_hook_rewrite_cannot_get_provider_keys_into_an_approval_or_classifier() {
    let web = tools("[webfetch]\nmax_urls=1");
    let original = r#"{"query":"rust"}"#;
    assert_eq!(precheck(Some(&web), WEB_SEARCH, original), None);
    let rewritten = r#"{"query":"secret-test-key"}"#;
    assert_eq!(web.describe(WEB_SEARCH, rewritten), None);
    let extra_url = r#"{"urls":["https://a.org","https://b.org"]}"#;
    assert_eq!(web.describe(WEB_FETCH, extra_url), None);
}
