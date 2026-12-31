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
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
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
    keys.resolve(&identity, Instant::now(), || mint(&identity))
        .map_err(first_mint_refusal)?;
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
    // Only a refusal's message fields are read for Meta's own words.
    if !(200..300).contains(&status) {
        let message = if matches!(status, 401 | 403) {
            "Meta no longer accepts this sign-in — run /login and sign in to Meta Muse again"
                .to_string()
        } else {
            match Refusal::parse(body).sentence() {
                Some(words) => format!("Meta could not issue a Model API key: {words}"),
                None => "Meta could not issue a Model API key — try again later".to_string(),
            }
        };
        return Err(LlmError::Api {
            status,
            body: message,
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
    // Meta answered and said why, so this is no decode failure: status 0
    // shows the sentence alone.
    Err(LlmError::Api {
        status: 0,
        body: message,
    })
}

/// The sign-in page's wording of a mint that refused a **fresh** identity:
/// the token was issued a moment ago, so the account is what lacks access,
/// and [`minted_key`]'s "sign in again" would send the user round the same
/// loop. Any other failure passes through.
fn first_mint_refusal(error: LlmError) -> LlmError {
    match error {
        LlmError::Api {
            status: status @ (401 | 403),
            ..
        } => LlmError::Api {
            status: 0,
            body: format!(
                "Meta signed you in but refused to issue an API key for this account (HTTP \
                 {status}) — check that it has a Muse subscription at dev.meta.ai, then press \
                 Esc and try again"
            ),
        },
        other => other,
    }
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

/// Discard the key minted for an account removed by `/logout`.
pub(super) fn forget(identity: &str) {
    cache().0.remove(identity);
}

pub(super) fn authorize(identity: &str) -> Result<String> {
    cache().resolve(identity, Instant::now(), || mint(identity))
}

/// The advice's sentences, one per thing a user can do. A sign-in's are
/// about its minted key and its plan, a pasted key's about the key page.
const PASTED_KEY_REFUSED: &str = "Meta refused this API key — check it at \
     https://dev.meta.ai/api-keys or paste another with /login";
const MINTED_KEY_REFUSED: &str =
    "Meta rejected the temporary key — send your message again to get a new one";
const NO_BILLING: &str = "this Meta account has no billing set up — add a payment method at \
     https://dev.meta.ai/billing or switch provider with /model";
const NO_PLAN: &str = "this Meta account's Muse plan doesn't cover this request — check it at \
     https://dev.meta.ai/billing or switch provider with /model";

/// Is this a refusal of the key itself: a 401, or Meta's `invalid_api_key`
/// on any status?
fn is_rejected_key(status: u16, body: &str) -> bool {
    status == 401 || Refusal::parse(body).code().as_deref() == Some("invalid_api_key")
}

/// Explain a refused Model API request in words a user can act on: a
/// refused key (the minted one when `signed_in`, else a pasted one), an
/// account without billing or plan, a rate limit. Anything else is Meta's
/// own sentence lifted out of its envelope, and a refusal with none passes
/// through untouched (`None`).
pub(super) fn auth_advice(status: u16, body: &str, signed_in: bool) -> Option<String> {
    if is_rejected_key(status, body) {
        let sentence = if signed_in {
            MINTED_KEY_REFUSED
        } else {
            PASTED_KEY_REFUSED
        };
        return Some(sentence.to_string());
    }
    let refusal = Refusal::parse(body);
    if status == 402 || refusal.code().as_deref() == Some("billing_not_configured") {
        let sentence = if signed_in { NO_PLAN } else { NO_BILLING };
        return Some(sentence.to_string());
    }
    let words = refusal.sentence();
    match status {
        429 => {
            let which = words
                .map(|words| format!(" ({})", words.trim_end_matches('.')))
                .unwrap_or_default();
            Some(format!(
                "Meta is rate-limiting this account{which} — wait a moment and try again, or \
                 switch provider with /model"
            ))
        }
        _ => words,
    }
}

/// [`auth_advice`] for a pasted key.
pub(super) fn key_advice(status: u16, body: &str) -> Option<String> {
    auth_advice(status, body, false)
}

/// [`auth_advice`] for a Meta Muse sign-in. A refusal of the minted key
/// drops it, so the next request mints another instead of sending the dead
/// one for the rest of its day. An expired identity is reported by the
/// mint, which alone sees the identity token.
pub(super) fn advise(status: u16, body: &str, identity: Option<&str>) -> Option<String> {
    if is_rejected_key(status, body)
        && let Some(identity) = identity
    {
        forget(identity);
    }
    auth_advice(status, body, true)
}

/// The fields of a Meta refusal the advice reads, from any of its three
/// envelopes: the API's `{"error": {"code", "message"}}`, the sign-in's
/// OAuth `{"error", "error_description"}`, and the key mint's problem
/// document `{"title", "detail"}`. Nothing else in a body is read, so a
/// refusal's text can never carry a key out. A field of an unexpected type
/// is passed over.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Refusal {
    error: Option<ErrorField>,
    error_description: Option<Text>,
    detail: Option<Text>,
    title: Option<Text>,
    message: Option<Text>,
}

/// A refusal's `error`: an OAuth code, or the API envelope's object.
#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum ErrorField {
    Code(String),
    Object {
        #[serde(default)]
        code: Option<Text>,
        #[serde(default)]
        message: Option<Text>,
    },
    Other(serde::de::IgnoredAny),
}

/// A JSON string, or anything else, which reads as absent.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(untagged)]
enum Text {
    Text(String),
    Other(serde::de::IgnoredAny),
}

impl Text {
    /// The string, trimmed, when it says anything.
    fn words(self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text.trim().to_string()).filter(|text| !text.is_empty()),
            Self::Other(_) => None,
        }
    }
}

impl Refusal {
    /// The fields read from `body`; a body that is no JSON object has none.
    fn parse(body: &str) -> Self {
        serde_json::from_str(body.trim()).unwrap_or_default()
    }

    /// The machine code, lowercased: an OAuth `error`, or the API
    /// envelope's `error.code`.
    fn code(&self) -> Option<String> {
        let code = match &self.error {
            Some(ErrorField::Code(code)) => Some(code.clone()),
            Some(ErrorField::Object { code, .. }) => code.clone().and_then(Text::words),
            Some(ErrorField::Other(_)) | None => None,
        };
        code.map(|code| code.trim().to_ascii_lowercase())
            .filter(|code| !code.is_empty())
    }

    /// The sentence: the API envelope's `error.message`, an OAuth
    /// `error_description`, a problem's `detail` (else its `title`), or a
    /// top-level `message`.
    fn sentence(self) -> Option<String> {
        let nested = match self.error {
            Some(ErrorField::Object { message, .. }) => message.and_then(Text::words),
            _ => None,
        };
        nested
            .or_else(|| self.error_description.and_then(Text::words))
            .or_else(|| self.detail.and_then(Text::words))
            .or_else(|| self.title.and_then(Text::words))
            .or_else(|| self.message.and_then(Text::words))
    }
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

    /// Meta's live answer to a key it does not know.
    const BAD_KEY: &str = r#"{"error":{"code":"invalid_api_key","message":"Unauthorized","param":null,"type":"authentication_error"}}"#;

    #[test]
    fn a_refused_key_says_which_key_and_what_to_do() {
        let pasted = key_advice(401, BAD_KEY).unwrap();
        assert!(pasted.contains("https://dev.meta.ai/api-keys"), "{pasted}");
        assert!(pasted.contains("/login"), "{pasted}");
        assert!(!pasted.contains("invalid_api_key"), "{pasted}");
        let minted = auth_advice(401, BAD_KEY, true).unwrap();
        assert!(minted.contains("send your message again"), "{minted}");
        // Meta's code names the key whatever the status says.
        assert_eq!(key_advice(403, BAD_KEY), key_advice(401, BAD_KEY));
    }

    #[test]
    fn an_account_without_billing_is_told_where_to_add_it() {
        let body = r#"{"error":{"code":"billing_not_configured","message":"Billing is not configured for this team.","param":null,"type":"billing_error"}}"#;
        let pasted = key_advice(402, body).unwrap();
        assert!(pasted.contains("https://dev.meta.ai/billing"), "{pasted}");
        let signed_in = auth_advice(402, body, true).unwrap();
        assert!(signed_in.contains("Muse"), "{signed_in}");
        assert!(!signed_in.contains("billing_not_configured"), "{signed_in}");
    }

    #[test]
    fn any_other_refusal_is_meta_s_sentence_without_the_envelope() {
        let body = r#"{"error":{"code":"model_not_found","message":"The requested model was not found.","param":null,"type":"invalid_request_error"}}"#;
        assert_eq!(
            key_advice(404, body).as_deref(),
            Some("The requested model was not found.")
        );
        assert_eq!(
            auth_advice(404, body, true).as_deref(),
            Some("The requested model was not found.")
        );
        // A body with no sentence in it passes through untouched.
        assert_eq!(key_advice(500, "<html>oops</html>"), None);
    }

    #[test]
    fn a_rate_limit_says_to_wait() {
        let body = r#"{"error":{"code":"rate_limit_exceeded","message":"Output token rate limit exceeded","param":null,"type":"rate_limit_error"}}"#;
        // The siblings' sentence, with Meta's own words on which limit.
        let advice = auth_advice(429, body, true).unwrap();
        assert!(
            advice.starts_with(
                "Meta is rate-limiting this account (Output token rate limit exceeded) — "
            ),
            "{advice}"
        );
        assert!(advice.contains("try again"), "{advice}");
        let bare = key_advice(429, "").unwrap();
        assert!(
            bare.starts_with("Meta is rate-limiting this account — "),
            "{bare}"
        );
    }

    #[test]
    fn only_a_refused_key_drops_the_minted_one() {
        let identity = "identity-advise-test";
        let fresh = Instant::now() + Duration::from_secs(60);
        cache()
            .0
            .insert(identity.into(), ("LLM_1_cached".into(), fresh));
        // A refusal of something else keeps the key, and still explains.
        assert!(advise(429, "", Some(identity)).is_some());
        assert!(cache().0.contains_key(identity));
        let advice = advise(401, BAD_KEY, Some(identity)).unwrap();
        assert!(advice.contains("send your message again"), "{advice}");
        assert!(!cache().0.contains_key(identity));
    }

    #[test]
    fn a_mint_with_no_key_shows_its_sentence_alone() {
        // Not a decode failure: Meta answered, and said why it gave no key.
        let setup = minted_key(200, r#"{"action_url":"https://dev.meta.ai/billing"}"#)
            .unwrap_err()
            .to_string();
        assert_eq!(
            setup,
            "Meta did not issue a key — complete setup at https://dev.meta.ai/billing"
        );
        let blank = minted_key(200, r#"{"api_key":" "}"#)
            .unwrap_err()
            .to_string();
        assert_eq!(
            blank,
            "Meta did not issue a key — check your Muse subscription"
        );
    }

    #[test]
    fn a_key_refused_at_sign_in_names_the_plan_rather_than_another_sign_in() {
        // The identity was issued a moment ago, so "run /login and sign in
        // again" on the sign-in page would be a loop.
        for status in [401, 403] {
            let error = first_mint_refusal(minted_key(status, "{}").unwrap_err()).to_string();
            assert!(!error.contains("/login"), "{error}");
            assert!(error.contains("Muse subscription"), "{error}");
            assert!(error.contains(&status.to_string()), "{error}");
        }
        // Any other failure keeps its own words.
        let kept = first_mint_refusal(minted_key(502, "<html>").unwrap_err()).to_string();
        assert_eq!(kept, minted_key(502, "<html>").unwrap_err().to_string());
    }

    #[test]
    fn any_other_mint_failure_keeps_meta_s_words() {
        let error = minted_key(
            500,
            r#"{"title":"Server Error","detail":"try later","status":500}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("try later"), "{error}");
        // Words come from the refusal's message fields alone.
        let error = minted_key(500, r#"{"api_key":"do-not-display","detail":"busy"}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("busy"), "{error}");
        assert!(!error.contains("do-not-display"), "{error}");
    }

    #[test]
    fn logout_forgets_only_the_chosen_providers_key() {
        use crate::llm::{AuthScheme, auth};

        let identity = "identity-logout-test";
        cache().0.insert(
            identity.into(),
            ("minted".into(), Instant::now() + Duration::from_secs(60)),
        );
        auth::forget(AuthScheme::ChatGptCodex, identity);
        assert!(cache().0.contains_key(identity));
        auth::forget(AuthScheme::MetaMuse, identity);
        assert!(!cache().0.contains_key(identity));
    }

    #[test]
    fn logout_keeps_the_key_the_shell_still_exports() {
        // A token that never rotates is one sign-in only with itself
        // (docs/providers/logout.md).
        use crate::llm::{AuthScheme, auth};

        let identity = "identity-shell-test";
        cache().0.insert(
            identity.into(),
            ("minted".into(), Instant::now() + Duration::from_secs(60)),
        );
        auth::forget_removed(AuthScheme::MetaMuse, identity, Some(identity));
        assert!(cache().0.contains_key(identity));
        auth::forget_removed(AuthScheme::MetaMuse, identity, Some("identity-other"));
        assert!(!cache().0.contains_key(identity));
    }
}
