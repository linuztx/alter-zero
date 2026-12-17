//! Offline contracts for the two native tools (docs/tools/web.md).
#[test]
fn shipped_file_uses_keenable_then_exa_and_bounds_both_operations() {
    let path = std::path::Path::new(file!())
        .parent()
        .unwrap()
        .join("../../../tools.toml");
    let text = std::fs::read_to_string(path).expect("shipped tools.toml");
    let defaults: toml::Value = toml::from_str(&text).unwrap();
    for tool in ["websearch", "webfetch"] {
        let order = defaults[tool]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(order, ["keenable", "exa"]);
        assert!(defaults[tool].get("timeout_seconds").is_none());
    }
    assert_eq!(defaults["websearch"]["max_results"].as_integer(), Some(10));
    assert!(defaults["webfetch"].get("max_urls").is_none());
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
    assert_eq!(
        config.websearch.providers,
        [Provider::Keenable, Provider::Exa]
    );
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
        "[websearch]\nmax_results=0",
        "[webfetch]\nmax_chars=0",
        "[websearch]\nmax_results=51",
    ] {
        assert!(Config::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn legacy_limits_do_not_disable_or_change_a_custom_provider_list() {
    let web = tools(
        "[websearch]\ntimeout_seconds=0\nproviders=['exa']\n[webfetch]\nmax_urls=1\ntimeout_seconds=301\nproviders=['jina']",
    );
    let args = r#"{"urls":["https://a.org","https://b.org"]}"#;
    assert_eq!(web.describe(WEB_FETCH, args).as_deref(), Some("jina"));
    assert_eq!(
        web.describe(WEB_SEARCH, r#"{"query":"rust"}"#).as_deref(),
        Some("exa")
    );
}

#[test]
fn only_the_config_home_is_read_and_errors_fail_closed() {
    let home = tempfile::tempdir().unwrap();
    let load = || WebSetup::load(Some(home.path()), Default::default(), |_| None);
    let file = home.path().join("tools.toml");
    assert_eq!(load().unwrap().config.webfetch.max_chars, 20_000);
    std::fs::write(&file, "").unwrap();
    assert_eq!(load().unwrap().config.websearch.max_results, 10);
    std::fs::write(&file, "[webfetch]\nmax_chars=200").unwrap();
    assert_eq!(load().unwrap().config.webfetch.max_chars, 200);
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
            .max_chars,
        20_000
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
        if name == WEB_FETCH {
            assert_eq!(schema["properties"]["urls"]["minItems"], 1);
            assert!(schema["properties"]["urls"].get("maxItems").is_none());
        }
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
        Some("keenable → exa")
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
                assert!(matches!(
                    op,
                    Operation::Search {
                        max_results: 10,
                        ..
                    }
                ));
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
    let mut tools = tools("");
    tools.search = false;
    assert!(tools.describe("websearch", r#"{"query":"rust"}"#).is_none());
    assert_eq!(tools.specs().len(), 1);
    for (name, args) in [
        ("websearch", json!({"query":"x"})),
        ("webfetch", json!({"urls":vec!["https://a.org"; 5_000]})),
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
    let mut short = page("https://a.org", &format!("a{}", "\x1b".repeat(10_000)));
    tools("").clean(&mut short);
    output::limit(&mut short, 20_000);
    assert_eq!(short.text, "a");
    assert!(short.text.capacity() <= 1);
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
        Some("keenable → exa")
    );
}

#[test]
fn only_runnable_web_calls_reach_hooks_and_the_classifier() {
    let mut web = tools("");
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
    assert_eq!(
        precheck(
            Some(&web),
            WEB_FETCH,
            r#"{"urls":["https://a.org","https://b.org"]}"#
        ),
        None
    );
}

#[test]
fn a_hook_rewrite_cannot_get_provider_keys_into_an_approval_or_classifier() {
    let web = tools("");
    let original = r#"{"query":"rust"}"#;
    assert_eq!(precheck(Some(&web), WEB_SEARCH, original), None);
    let rewritten = r#"{"query":"secret-test-key"}"#;
    assert_eq!(web.describe(WEB_SEARCH, rewritten), None);
    let mut urls = vec!["https://a.org"; 10];
    urls.push("https://b.org/secret-test-key");
    let rewritten = json!({"urls":urls}).to_string();
    assert_eq!(
        precheck(Some(&web), WEB_FETCH, &rewritten).as_deref(),
        Some(PRIVATE)
    );
    assert_eq!(web.describe(WEB_FETCH, &rewritten), None);
}

#[test]
fn a_rate_limit_skips_remaining_batches_and_retries_only_unresolved_pages() {
    let urls: Vec<_> = (0..21)
        .map(|i| format!("https://example.org/{i}"))
        .collect();
    let mut seen = Vec::new();
    let result = fetch_pages(
        &[
            Provider::Keenable,
            Provider::Exa,
            Provider::Parallel,
            Provider::Tavily,
        ],
        urls.clone(),
        100,
        |provider, batch| {
            seen.push((provider, batch.to_vec()));
            if provider != Provider::Tavily && batch[0] != urls[0] {
                return Err(Failure::RateLimited(None));
            }
            Ok(Reply {
                pages: batch
                    .iter()
                    .map(|url| page(&format!("{url}#extra"), "read"))
                    .collect(),
                ..Reply::default()
            })
        },
    );
    assert!(result.ok, "{result:?}");
    assert_eq!(
        seen,
        [
            (Provider::Keenable, urls[..10].to_vec()),
            (Provider::Keenable, urls[10..20].to_vec()),
            (Provider::Exa, urls[10..20].to_vec()),
            (Provider::Parallel, urls[10..20].to_vec()),
            (Provider::Tavily, urls[10..20].to_vec()),
            (Provider::Tavily, urls[20..].to_vec()),
        ]
    );
    assert!(!result.output.contains("#extra"));
}

#[test]
fn fetch_batches_share_approval_order_deadline_and_budget() {
    let mut input = (0..21)
        .map(|i| format!("https://example.org/{i}"))
        .collect::<Vec<_>>();
    input.push("https://example.org/0#duplicate".to_string());
    let args = json!({"urls":input,"max_chars":41}).to_string();
    assert_eq!(permission_body(WEB_FETCH, &args).unwrap(), input.join("\n"));
    let mut attempts = Vec::new();
    let result = tools("").execute(
        WEB_FETCH,
        &args,
        &CancelToken::new(),
        |provider, op, deadline| {
            let Operation::Fetch { urls, .. } = op else {
                unreachable!()
            };
            attempts.push((provider, urls.to_vec(), deadline));
            if provider == Provider::Keenable && urls.len() == 1 {
                return Err(Failure::RateLimited(None));
            }
            Ok(Reply {
                pages: urls
                    .iter()
                    .rev()
                    .map(|url| {
                        page(
                            url,
                            if url.ends_with("/0") {
                                "a"
                            } else {
                                "🌊🌊🌊🌊🌊"
                            },
                        )
                    })
                    .collect(),
                ..Reply::default()
            })
        },
    );
    assert!(result.ok, "{result:?}");
    let deadline = attempts[0].2;
    assert_eq!(
        attempts,
        [
            (Provider::Keenable, input[..10].to_vec(), deadline),
            (Provider::Keenable, input[10..20].to_vec(), deadline),
            (Provider::Keenable, input[20..21].to_vec(), deadline),
            (Provider::Exa, input[20..21].to_vec(), deadline),
        ]
    );
    assert!(result.output.starts_with("Read 21 pages · 41 characters"));
    assert_eq!(result.output.matches('🌊').count(), 40);
    let urls = result
        .output
        .lines()
        .filter_map(|line| line.strip_prefix("URL: "))
        .collect::<Vec<_>>();
    assert_eq!(urls, &input[..21]);
}

#[test]
fn retained_page_text_stays_bounded_between_batches_without_losing_the_fair_split() {
    for max in [1, 321] {
        let mut slots: Vec<_> = (0..81)
            .map(|i| ReadPage {
                url: format!("https://example.org/{i}"),
                provider: Provider::Keenable,
                page: None,
            })
            .collect();
        let mut budget = output::FetchBudget::new(max);
        let long = "🌊".repeat(1_000);
        for i in (0..slots.len()).rev() {
            let body = if i == 0 { "a" } else { &long };
            let result = page(&slots[i].url, body);
            budget.keep(&mut slots, i, result);
            let held: usize = slots
                .iter()
                .filter_map(|s| s.page.as_ref())
                .map(|p| p.text.capacity())
                .sum();
            assert!(held <= 4 * (2 * max + slots.len()), "retained {held} bytes");
        }
        let result = output::fetch(&[Provider::Keenable], slots, budget);
        assert_eq!(result.output.matches('🌊').count(), max - 1);
    }
}

#[test]
fn a_partial_tools_file_sets_other_defaults_without_changing_web_recipients() {
    let cfg = Config::parse(
        "[bash]\ntimeout_seconds=12\n[bashwait]\nwait_seconds=0\n[read]\nmax_lines=4\n[agent]\nrun_in_background=false\n[agentoutput]\nwait_seconds=1\n[imagegen]\nsize='1024x1536'\nquality='high'"
    ).expect("built-in defaults");
    let shipped = Config::parse("").unwrap();
    assert_eq!(
        shipped.defaults,
        crate::llm::tool_defaults::ToolDefaults::default()
    );
    assert_eq!(cfg.websearch.providers, shipped.websearch.providers);
    assert_eq!(cfg.defaults.bash.timeout_seconds, 12);
    assert_eq!(cfg.defaults.powershell, shipped.defaults.powershell);
    assert_eq!(cfg.defaults.bashwait.wait_seconds, 0);
    assert_eq!(cfg.defaults.read.max_lines, 4);
    assert!(!cfg.defaults.agent.run_in_background);
    assert_eq!(cfg.defaults.agentoutput.wait_seconds, 1);
    assert_eq!(json!(cfg.defaults.imagegen.quality), "high");
    assert_eq!(json!(cfg.defaults.imagegen.size), "1024x1536");
    for bad in [
        "[bash]\ntimeout_seconds=0",
        "[powershell]\ntimeout_seconds=601",
        "[bashwait]\nwait_seconds=601",
        "[powershellwait]\nwait_seconds=-1",
        "[read]\nmax_lines=0",
        "[agent]\nrun_in_background=1",
        "[agentoutput]\nwait_seconds=601",
        "[imagegen]\nquality='best'",
        "[imagegen]\nsize='1x1'",
    ] {
        assert!(Config::parse(bad).is_err(), "{bad}");
    }
}
