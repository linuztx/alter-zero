//! The trusted tools.toml overlay and provider credentials (docs/tools/web.md).

use std::io::{ErrorKind, Read};
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;

use crate::llm::hooks::ConversationCell;
use crate::llm::tool_defaults::ToolDefaults;
use crate::secrets::SecretValue;

pub(super) const MAX_RESULTS: usize = 50;
pub(super) const MAX_CHARS: usize = 100_000;
const DEFAULTS: &str = include_str!("../../../tools.toml");

/// Also protected from substitution into project MCP URLs and headers.
pub const KEY_NAMES: [&str; 5] = [
    "KEENABLE_API_KEY",
    "EXA_API_KEY",
    "PARALLEL_API_KEY",
    "TAVILY_API_KEY",
    "JINA_API_KEY",
];

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Provider {
    Keenable,
    Exa,
    Parallel,
    Tavily,
    Jina,
}

impl Provider {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Keenable => "keenable",
            Self::Exa => "exa",
            Self::Parallel => "parallel",
            Self::Tavily => "tavily",
            Self::Jina => "jina",
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Config {
    #[serde(flatten)]
    pub defaults: ToolDefaults,
    pub websearch: Search,
    pub webfetch: Fetch,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    pub providers: Vec<Provider>,
    pub max_results: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fetch {
    pub providers: Vec<Provider>,
    pub max_chars: usize,
}

impl Config {
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        // There is one layer of tables. Replace each supplied value whole,
        // in particular the provider array. Do not echo an offending line:
        // a misplaced credential in a user-edited file must stay private.
        let mut merged: toml::Table = toml::from_str(DEFAULTS).expect("embedded tools.toml");
        let patch: toml::Table = toml::from_str(text).map_err(|e| {
            let pos = e.span().map_or(0, |s| s.start);
            let line = text.as_bytes()[..pos.min(text.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1;
            format!("Invalid TOML at line {line}")
        })?;
        for (name, fields) in patch {
            let block = merged
                .get_mut(&name)
                .and_then(toml::Value::as_table_mut)
                .ok_or("Unknown tool section")?;
            let toml::Value::Table(fields) = fields else {
                return Err(format!("Expected a table for {name}"));
            };
            for (field, value) in fields {
                // Older overrides can still restrict the destinations. Ignore
                // the retired limits without discarding that privacy choice.
                if matches!(
                    (name.as_str(), field.as_str()),
                    ("websearch" | "webfetch", "timeout_seconds") | ("webfetch", "max_urls")
                ) {
                    continue;
                }
                let slot = block
                    .get_mut(&field)
                    .ok_or_else(|| format!("Unknown setting in [{name}]"))?;
                *slot = value;
            }
        }
        let parsed: Self = toml::Value::Table(merged)
            .try_into()
            .map_err(|_| "Invalid tool setting or provider name")?;
        parsed.defaults.validate()?;
        let search = &parsed.websearch;
        let fetch = &parsed.webfetch;
        for (name, providers) in [
            ("websearch", &search.providers),
            ("webfetch", &fetch.providers),
        ] {
            if providers.is_empty()
                || providers
                    .iter()
                    .enumerate()
                    .any(|(i, p)| providers[..i].contains(p))
            {
                return Err(format!(
                    "{name}.providers needs a non-empty list without duplicates"
                ));
            }
        }
        if search.providers.contains(&Provider::Jina) {
            return Err("jina supports webfetch only".into());
        }
        for (field, value, cap) in [
            ("websearch.max_results", search.max_results, MAX_RESULTS),
            ("webfetch.max_chars", fetch.max_chars, MAX_CHARS),
        ] {
            if !(1..=cap).contains(&value) {
                return Err(format!("{field} must be between 1 and {cap}"));
            }
        }
        Ok(parsed)
    }
}

fn read_override(home: Option<&Path>) -> Result<String, String> {
    let Some(home) = home else {
        return Ok(String::new());
    };
    let path = home.join("tools.toml");
    let mut text = String::new();
    match crate::builtins::open_regular(&path) {
        Ok(None) => return Err("Expected a regular file".into()),
        Ok(Some(file)) => {
            const LIMIT: u64 = 64 * 1024;
            let n = file
                .take(LIMIT + 1)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            if n as u64 > LIMIT {
                return Err("File exceeds 64 KiB".into());
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound && !path.is_symlink() => {}
        Err(e) => return Err(e.to_string()),
    }
    Ok(text)
}

/// Per-session inputs shared with the tool thread. No HTTP client until a call.
#[derive(Clone, Debug)]
pub struct WebSetup {
    pub(super) config: Arc<Config>,
    pub(super) conversation: ConversationCell,
    pub(super) keys: Arc<[Option<SecretValue>; 5]>,
}

impl super::WebTools {
    pub(in crate::llm) fn defaults(&self) -> &ToolDefaults {
        &self.setup.config.defaults
    }
}

impl WebSetup {
    /// Only read `tools.toml` under the supplied configuration home. A broken
    /// override disables both tools instead of silently changing recipients.
    pub fn load(
        home: Option<&Path>,
        conversation: ConversationCell,
        key: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, String> {
        let config = read_override(home)
            .and_then(|text| Config::parse(&text))
            .map_err(|why| format!("Web tools unavailable · tools.toml · {why}"))?;
        let keys = KEY_NAMES.map(|name| {
            key(name)
                .filter(|s| !s.trim().is_empty())
                .map(SecretValue::new)
        });
        Ok(Self {
            config: Arc::new(config),
            conversation,
            keys: Arc::new(keys),
        })
    }
}
