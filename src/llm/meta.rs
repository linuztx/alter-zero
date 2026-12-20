//! Meta Model API keys and the Muse subscription device-code sign-in.
//! The live list decides availability, and the catalog
//! fills gaps in the bare model records. See `docs/providers/meta.md`.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::device::{self, DeviceCode};
use super::reasoning::{LevelDescriptions, ReasoningEffort, ReasoningSupport, ThinkingMode};
use super::{ClientKind, LlmError, ModelEntry, Result};
use crate::stream::CancelToken;

/// Facts absent from both /models and /models/{id}. Keep the version table
/// together so the picker and the Responses request agree on the model.
struct Muse {
    name: &'static str,
    max_output: u64,
    supports_max: bool,
    /// The level Meta runs with none sent, as each family's page names it.
    default_effort: ReasoningEffort,
}

fn muse(id: &str) -> Option<Muse> {
    use ReasoningEffort::{High, Max};

    let (name, max_output, supports_max, default_effort) = match id {
        "muse-ember-1.0" => ("Muse Ember 1.0", 524_288, true, Max),
        "muse-ember-1.1" => ("Muse Ember 1.1", 524_288, true, Max),
        "muse-spark-1.1" => ("Muse Spark 1.1", 131_072, false, High),
        "muse-spark-1.2" => ("Muse Spark 1.2", 131_072, false, High),
        "muse-spark-1.2-contributor" => ("Muse Spark 1.2 Contributor", 131_072, false, High),
        "muse-spark-1.3" => ("Muse Spark 1.3", 131_072, true, High),
        "muse-spark-1.3-contributor" => ("Muse Spark 1.3 Contributor", 131_072, true, High),
        "muse-wonder-1.0" => ("Muse Wonder 1.0", 131_072, true, Max),
        _ => return None,
    };
    Some(Muse {
        name,
        max_output,
        supports_max,
        default_effort,
    })
}

pub(super) fn is_provider(id: &str) -> bool {
    matches!(id, "meta" | "meta_muse")
}

pub(super) fn serves(cfg: &super::ModelConfig) -> bool {
    cfg.auth == super::AuthScheme::MetaMuse || is_provider(&cfg.provider_id)
}

pub(super) fn max_output(id: &str) -> Option<u64> {
    muse(id).map(|model| model.max_output)
}

/// Meta mixes its media and segmentation models into the same listing.
/// Keep new chat versions selectable without guessing their limits.
pub(super) fn chat_entry(mut entry: ModelEntry) -> Option<ModelEntry> {
    use ReasoningEffort::{High, Low, Max, Medium, Minimal, XHigh};

    let Some(model) = muse(&entry.id) else {
        return ["muse-ember-", "muse-spark-", "muse-wonder-"]
            .iter()
            .any(|family| entry.id.starts_with(family))
            .then_some(entry);
    };
    if entry.display_name == entry.id {
        entry.display_name = model.name.to_string();
    }
    entry.context.get_or_insert(1_048_576);
    entry.vision.get_or_insert(true);
    entry.reasoning.get_or_insert_with(|| {
        let mut efforts = vec![Minimal, Low, Medium, High, XHigh];
        if model.supports_max {
            efforts.push(Max);
        }
        ReasoningSupport {
            efforts,
            can_disable: false,
            default_effort: Some(ThinkingMode::Effort(model.default_effort)),
            descriptions: Some(LevelDescriptions::NONE),
        }
    });
    Some(entry)
}

const CLIENT_ID: &str = "1031625952748946";
const AUTH: &str = "https://auth.meta.com";
const API: &str = "https://api.meta.ai";
const KEY_LIFETIME: Duration = Duration::from_secs(24 * 3600 - 300);

/// The login endpoints are independent of any inference proxy. A local
/// integration test can point all three at a single loopback server.
fn endpoint(origin: &str, path: &str) -> String {
    let local = std::env::var("ALTER_ZERO_META_ISSUER").ok().filter(|base| {
        url::Url::parse(base).is_ok_and(|url| {
            matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
                && matches!(url.scheme(), "http" | "https")
        })
    });
    format!(
        "{}{path}",
        local.as_deref().unwrap_or(origin).trim_end_matches('/')
    )
}

/// Without a User-Agent Meta can redirect to an unsupported-browser page.
/// A proxy can also answer with HTML directly. Never display either body.
fn device_page_error(status: u16, body: &str) -> Option<&'static str> {
    match status {
        300..=399 => Some("Meta redirected sign-in — check access to auth.meta.com"),
        200..=299 if !body.trim_start().starts_with('{') => {
            Some("Missing Meta sign-in data — check access to auth.meta.com")
        }
        _ => None,
    }
}

/// Start a Meta Muse device sign-in.
///
/// # Errors
/// Returns an error if the request fails or has no usable approval page.
pub fn request_device_code() -> Result<DeviceCode> {
    let url = endpoint(AUTH, "/oidc/device/authorization/");
    let (status, body) =
        device::post_form(ClientKind::MetaAuth, &url, format!("client_id={CLIENT_ID}"))?;
    if let Some(message) = device_page_error(status, &body) {
        return Err(LlmError::Api {
            status,
            body: message.into(),
        });
    }
    if !(200..300).contains(&status) {
        return Err(LlmError::Api {
            status,
            body: "Meta refused the device code request".into(),
        });
    }
    DeviceCode::parse(&body)
}

fn poll_verdict(status: u16, body: &str) -> device::Poll {
    if let Some(message) = device_page_error(status, body) {
        return device::Poll::Denied(message.into());
    }
    device::poll_verdict("Meta", status, body, false)
}

/// Confirm that the identity can mint a Model API key before storing it.
/// The key stays in the cache and only the identity goes to the key store.
///
/// # Errors
/// A cancelled, expired or denied device grant, or a failed key exchange.
pub fn await_approval(device: &DeviceCode, cancel: &CancelToken) -> Result<String> {
    let url = endpoint(AUTH, "/oidc/device/token/");
    let identity = device::await_token(
        ClientKind::MetaAuth,
        device,
        cancel,
        CLIENT_ID,
        &url,
        poll_verdict,
    )?
    .access_token;
    let mut keys = cache();
    if cancel.is_cancelled() {
        return Err(LlmError::Cancelled);
    }
    keys.0.remove(&identity);
    keys.resolve(&identity, Instant::now(), || mint(&identity))?;
    Ok(identity)
}

fn mint(identity: &str) -> Result<String> {
    let response = super::cached_client(device::OP_TIMEOUT, ClientKind::MetaAuth)?
        .post(endpoint(API, "/muse-code/key"))
        .bearer_auth(identity)
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .header("x-api-version", "1.0.0")
        .body("{}")
        .send()
        .map_err(|e| LlmError::transport(&e))?;
    minted_key(response.status().as_u16(), &device::read_body(response))
}

fn minted_key(status: u16, body: &str) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct Mint {
        api_key: Option<String>,
        action_url: Option<String>,
    }
    // Never put the raw mint response on the login page. It can carry a key.
    if !(200..300).contains(&status) {
        let message = if matches!(status, 401 | 403) {
            "Meta no longer accepts this sign-in — run /login and sign in to Meta Muse again"
        } else {
            "Meta could not issue a Model API key — try again later"
        };
        return Err(LlmError::Api {
            status,
            body: message.into(),
        });
    }
    let mint: Mint = serde_json::from_str(body)
        .map_err(|_| LlmError::Decode("invalid Meta key response".into()))?;
    if let Some(key) = mint.api_key.filter(|key| !key.trim().is_empty()) {
        return Ok(key.trim().to_string());
    }
    let message = match mint.action_url.filter(|url| device::is_trusted_link(url)) {
        Some(link) => format!("Meta did not issue a key — complete setup at {link}"),
        None => "Meta did not issue a key — check your Muse subscription".into(),
    };
    Err(LlmError::Decode(message))
}

/// Serialize mints so the picker, chat and background workers share a key.
/// Only these workers acquire the lock. The UI never waits for a mint.
#[derive(Default)]
struct KeyCache(HashMap<String, (String, Instant)>);

impl KeyCache {
    fn resolve(
        &mut self,
        identity: &str,
        now: Instant,
        mint_key: impl FnOnce() -> Result<String>,
    ) -> Result<String> {
        self.0.retain(|_, (_, until)| *until > now);
        if let Some((key, _)) = self.0.get(identity) {
            return Ok(key.clone());
        }
        let key = mint_key()?;
        self.0
            .insert(identity.into(), (key.clone(), now + KEY_LIFETIME));
        Ok(key)
    }
}

fn cache() -> MutexGuard<'static, KeyCache> {
    static KEYS: OnceLock<Mutex<KeyCache>> = OnceLock::new();
    KEYS.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(super) fn authorize(identity: &str) -> Result<String> {
    cache().resolve(identity, Instant::now(), || mint(identity))
}

/// Only the Model API rejected its key. An expired identity is reported
/// separately by the mint endpoint, which alone sees the identity token.
pub(super) fn advise(status: u16, body: &str, identity: Option<&str>) -> Option<String> {
    if status != 401 && !(status == 403 && body.contains("invalid_api_key")) {
        return None;
    }
    if let Some(identity) = identity {
        cache().0.remove(identity);
    }
    Some("Meta rejected the temporary key — send your message again to get a new one".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_intercepted_poll_reports_the_login_host_without_echoing_the_page() {
        for (status, body) in [
            (302, ""),
            (200, "  <!DOCTYPE html><title>private page</title>"),
        ] {
            let device::Poll::Denied(reason) = poll_verdict(status, body) else {
                panic!("a browser page cannot approve the device");
            };
            assert!(reason.contains("check access to auth.meta.com"), "{reason}");
            assert!(!reason.contains("private page"));
        }
        assert_eq!(poll_verdict(503, "<html>busy"), device::Poll::Retry);
    }

    #[test]
    fn only_successful_polls_can_supply_a_meta_identity() {
        let body = r#"{"access_token":"identity"}"#;
        assert!(matches!(poll_verdict(200, body), device::Poll::Approved(_)));
        assert!(matches!(poll_verdict(400, body), device::Poll::Denied(_)));
        assert_eq!(
            poll_verdict(400, r#"{"error":"slow_down","interval":7}"#),
            device::Poll::SlowDown(Some(7))
        );
        assert_eq!(
            poll_verdict(400, r#"{"error":"authorization_pending"}"#),
            device::Poll::Pending
        );
        let device = DeviceCode::parse(
            r#"{"device_code":"d","user_code":"U","verification_uri":"https://auth.meta.com/device/"}"#,
        ).unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(matches!(
            await_approval(&device, &cancel),
            Err(LlmError::Cancelled)
        ));
    }

    #[test]
    fn mint_failures_distinguish_expiry_from_setup_and_never_show_tokens() {
        let secret = r#"{"api_key":"do-not-display"}"#;
        assert_eq!(minted_key(200, secret).unwrap(), "do-not-display");
        for status in [401, 403, 500] {
            let shown = minted_key(status, secret).unwrap_err().to_string();
            assert!(!shown.contains("do-not-display"));
            assert_eq!(shown.contains("/login"), status != 500);
        }
        let setup = minted_key(200, r#"{"action_url":"https://dev.meta.ai/billing"}"#).unwrap_err();
        assert!(setup.to_string().contains("https://dev.meta.ai/billing"));
        for invalid in [
            r#"{"api_key":" "}"#,
            r#"{"action_url":"file:///unsafe"}"#,
            "not json",
        ] {
            let shown = minted_key(200, invalid).unwrap_err().to_string();
            assert!(!shown.contains("unsafe"));
        }
    }

    #[test]
    fn the_key_cache_is_per_identity_and_renews_before_a_day() {
        let mut keys = KeyCache::default();
        let now = Instant::now();
        let key = keys.resolve("one", now, || Ok("first".into())).unwrap();
        assert_eq!(key, "first");
        let later = now + Duration::from_secs(23 * 3600);
        assert_eq!(
            keys.resolve("one", later, || panic!("cached")).unwrap(),
            "first"
        );
        assert_eq!(
            keys.resolve("two", later, || Ok("other".into())).unwrap(),
            "other"
        );
        let tomorrow = now + Duration::from_secs(24 * 3600 - 1);
        assert_eq!(
            keys.resolve("one", tomorrow, || Ok("renewed".into()))
                .unwrap(),
            "renewed"
        );
        assert_eq!(
            keys.resolve("two", tomorrow, || panic!("still fresh"))
                .unwrap(),
            "other"
        );
    }
}
