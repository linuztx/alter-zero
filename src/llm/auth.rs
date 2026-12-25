//! What a request authenticates with, and where it goes — the one seam every
//! outbound call resolves through, whatever the provider's [`AuthScheme`].
//!
//! Account providers keep a long-lived token in the `.env` key store,
//! exchanged (and cached in memory) for the short-lived credential the API
//! actually takes. GitHub Copilot's exchange additionally names the account's
//! own host; OpenAI's additionally names the account the backend routes on,
//! and Anthropic's the beta its bearer must carry — all as headers. So the
//! seam answers three things, not one, and the third is what a
//! `(bearer, base)` pair could not carry.
//!
//! It answers a fourth by implication: **where** the credential goes. Every
//! provider but one puts it on `Authorization: Bearer`; Anthropic's Messages
//! API puts a pasted key on `x-api-key` and refuses a request carrying both.
//! That is a property of the (scheme, wire format) *pair*, which is why it is
//! decided here rather than by either alone.
//!
//! And a fifth, for one scheme alone: the Google Antigravity sign-in names
//! the account's Cloud Code **project**, which that API carries in the
//! request body rather than in a header (`docs/providers/antigravity.md`).
//!
//! See `docs/providers/copilot.md`, `docs/providers/chatgpt.md`, `docs/providers/claude.md`,
//! `docs/providers/cline.md`, `docs/providers/antigravity.md` and `docs/providers/xai.md`.

use super::config::{AuthScheme, ModelConfig, WireApi};
use super::{Result, antigravity, chatgpt, claude, cline, copilot, xai};

/// Drop just this provider's minted credentials and in-memory rotations
/// (docs/providers/logout.md). Meta serializes mints under its cache lock,
/// so callers on the UI thread must dispatch that case to a worker.
pub fn forget(scheme: AuthScheme, token: &str) {
    match scheme {
        AuthScheme::GithubCopilot => copilot::forget(token),
        AuthScheme::ChatGptCodex => chatgpt::forget(token),
        AuthScheme::AnthropicConsole => claude::forget(token),
        AuthScheme::ClaudeProMax => claude::PRO_MAX_TOKENS.forget(token),
        AuthScheme::ClineAccount => cline::forget(token),
        AuthScheme::GoogleAntigravity => antigravity::forget(token),
        AuthScheme::XaiGrok => xai::forget(token),
        AuthScheme::MetaMuse => super::meta::forget(token),
        AuthScheme::ApiKey | AuthScheme::OptionalKey => {}
    }
}

/// [`forget`] a saved token `/logout` removed, unless the shell still
/// exports the same sign-in. The session goes on with the shell's token,
/// which presents whatever the saved one rotated into: forgetting that
/// chain would leave it presenting a retired token
/// (docs/providers/logout.md).
pub fn forget_removed(scheme: AuthScheme, removed: &str, exported: Option<&str>) {
    if !exported.is_some_and(|kept| same_sign_in(scheme, kept, removed)) {
        forget(scheme, removed);
    }
}

/// Whether two tokens are one sign-in in this process. A token that never
/// rotates is one only with itself.
fn same_sign_in(scheme: AuthScheme, a: &str, b: &str) -> bool {
    match scheme {
        AuthScheme::ChatGptCodex => chatgpt::same_chain(a, b),
        AuthScheme::AnthropicConsole => claude::same_chain(a, b),
        AuthScheme::ClaudeProMax => claude::PRO_MAX_TOKENS.same_chain(a, b),
        AuthScheme::ClineAccount => cline::same_chain(a, b),
        AuthScheme::GoogleAntigravity => antigravity::same_chain(a, b),
        AuthScheme::XaiGrok => xai::same_chain(a, b),
        AuthScheme::GithubCopilot
        | AuthScheme::MetaMuse
        | AuthScheme::ApiKey
        | AuthScheme::OptionalKey => a == b,
    }
}

/// How one request authenticates itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestAuth {
    /// The `Authorization: Bearer` value, when there is one. `None` for a
    /// provider that was never signed in to — the `/model` picker builds
    /// configs for those, and a request is simply not made.
    pub bearer: Option<String>,
    /// A base URL that **outranks** the configured one: a Copilot
    /// Business/Enterprise seat is served from a host `providers.toml` cannot
    /// know. `None` leaves the file's base in force.
    pub base: Option<String>,
    /// Headers the credential itself implies — the account the request is
    /// made on behalf of, and the client identity that account expects.
    /// Merged on top of the provider's static `extra_headers`.
    pub headers: Vec<(String, String)>,
    /// The Cloud Code project the request bills to — the one credential fact
    /// that rides the request **body** (`docs/providers/antigravity.md`). `None` for
    /// every scheme but the Google Antigravity sign-in.
    pub project: Option<String>,
}

impl RequestAuth {
    /// Retire a rejected subscription bearer without losing the latest
    /// rotated refresh token needed for the next request.
    pub(super) fn reject_bearer(&self, cfg: &ModelConfig) {
        if cfg.auth == AuthScheme::ClaudeProMax
            && let (Some(token), Some(bearer)) = (&cfg.api_key, &self.bearer)
        {
            claude::PRO_MAX_TOKENS.reject_access(token, bearer);
        }
    }

    /// The plain case: a stored key, the configured base, nothing implied.
    fn key(api_key: Option<String>) -> Self {
        Self {
            bearer: api_key,
            base: None,
            headers: Vec::new(),
            project: None,
        }
    }

    /// A pasted key that rides a **header of its own** rather than
    /// `Authorization: Bearer`. Anthropic's Messages API takes an API key as
    /// `x-api-key` and reserves the bearer for OAuth — sending both is
    /// refused outright, so the two are alternatives, not a fallback pair.
    fn keyed_header(name: &str, api_key: Option<String>) -> Self {
        let headers = api_key
            .filter(|k| !k.is_empty())
            .map(|key| vec![(name.to_string(), key)])
            .unwrap_or_default();
        Self {
            bearer: None,
            base: None,
            headers,
            project: None,
        }
    }
}

/// The refusal for a sign-in provider with no stored token: what to do, by
/// the words of the `/login` row that does it — one sentence, shared by the
/// catalog fetch and the usage read, so the two cannot name different rows.
pub(crate) const NOT_SIGNED_IN: &str =
    "not signed in — run /login and choose Sign in with an account";

/// Resolve `cfg` into what its next request needs.
///
/// - **[`AuthScheme::ApiKey`]** → the stored key and nothing else, with **no
///   I/O at all**. Every ordinary provider's path is byte-identical to what
///   it was before the subscriptions existed. [`AuthScheme::OptionalKey`] is
///   the same answer, a stored key or none (`docs/providers/ollama.md`).
/// - **[`AuthScheme::GithubCopilot`]** → the exchanged Copilot bearer and the
///   account's own host (`docs/providers/copilot.md`).
/// - **[`AuthScheme::ChatGptCodex`]** → an access token minted from the
///   stored refresh token, plus the `chatgpt-account-id` the backend routes
///   on (`docs/providers/chatgpt.md`).
/// - **[`AuthScheme::AnthropicConsole`]** → an access token minted from the
///   stored refresh token, plus the `anthropic-beta` an OAuth bearer must
///   carry on the Messages API (`docs/providers/claude.md`).
/// - **[`AuthScheme::ClaudeProMax`]** → a Claude.ai bearer and its
///   subscription-only client headers (`docs/providers/claude.md`).
/// - **[`AuthScheme::ClineAccount`]** → an access token minted from the
///   stored refresh token, spelled `workos:<jwt>` because that is the form
///   Cline's API takes (`docs/providers/cline.md`).
/// - **[`AuthScheme::GoogleAntigravity`]** → an access token minted from the
///   stored refresh token, the agy CLI `User-Agent` the backend gates its
///   catalog on, and the account's Cloud Code project (`docs/providers/antigravity.md`).
/// - **[`AuthScheme::XaiGrok`]** → an access token minted from the stored
///   refresh token — which every mint rotates — and nothing beside it
///   (`docs/providers/xai.md`).
/// - **[`AuthScheme::MetaMuse`]** → a Model API key minted from the stored
///   Meta identity token (`docs/providers/meta.md`).
///
/// A subscription config with no stored token resolves to an empty
/// [`RequestAuth`] rather than calling out: the `/model` picker builds configs
/// for providers that were never signed in to, and an exchange attempt there
/// would hang the fetch on a request that can only fail.
///
/// # Errors
/// An exchange or refresh the provider refused becomes an
/// [`LlmError`](super::LlmError); [`AuthScheme::ApiKey`] is infallible.
pub(crate) fn request_auth(cfg: &ModelConfig) -> Result<RequestAuth> {
    let stored = cfg.api_key.as_deref().filter(|k| !k.is_empty());
    match cfg.auth {
        // The Messages API is the one wire format whose key is not a bearer.
        // It is the *pair* that decides, not either half: an Anthropic key
        // reaching a chat-completions shim is still a bearer, and an OpenAI
        // key never becomes an `x-api-key`.
        AuthScheme::ApiKey if cfg.wire_api == WireApi::Anthropic => {
            Ok(RequestAuth::keyed_header("x-api-key", cfg.api_key.clone()))
        }
        // A key that is optional rides exactly as a required one does when
        // it is there — and, unlike every other scheme, its absence is not a
        // request that cannot be made (`docs/providers/ollama.md`).
        AuthScheme::ApiKey | AuthScheme::OptionalKey => Ok(RequestAuth::key(cfg.api_key.clone())),
        AuthScheme::AnthropicConsole => {
            let Some(refresh) = stored else {
                return Ok(RequestAuth::default());
            };
            let access = claude::authorize(refresh)?;
            Ok(RequestAuth {
                bearer: Some(access.bearer),
                base: None,
                // An OAuth bearer is refused on `/v1/messages` without this;
                // a pasted key is refused *with* it. It belongs to the
                // credential, which is why it is here and not in the file.
                headers: vec![("anthropic-beta".to_string(), claude::OAUTH_BETA.to_string())],
                project: None,
            })
        }
        AuthScheme::ClaudeProMax => {
            let Some(refresh) = stored else {
                return Ok(RequestAuth::default());
            };
            let access = claude::authorize_pro_max(refresh, &cfg.api_key_env)?;
            Ok(RequestAuth {
                bearer: Some(access.bearer),
                headers: vec![
                    (
                        "anthropic-beta".into(),
                        format!("claude-code-20250219,{}", claude::OAUTH_BETA),
                    ),
                    ("user-agent".into(), "claude-cli/2.1.322".into()),
                    ("x-app".into(), "cli".into()),
                    (
                        "anthropic-dangerous-direct-browser-access".into(),
                        "true".into(),
                    ),
                ],
                ..RequestAuth::default()
            })
        }
        AuthScheme::ClineAccount => {
            let Some(refresh) = stored else {
                return Ok(RequestAuth::default());
            };
            // The bearer comes back `workos:`-prefixed: the spelling is part
            // of the credential, applied where it is minted
            // (`cline::bearer_for`) rather than here, so every caller of that
            // module gets the wire form and not just this seam.
            let access = cline::authorize(refresh)?;
            Ok(RequestAuth {
                bearer: Some(access.bearer),
                base: None,
                headers: Vec::new(),
                project: None,
            })
        }
        AuthScheme::GoogleAntigravity => {
            let Some(refresh) = stored else {
                return Ok(RequestAuth::default());
            };
            // The account's project is looked up on the configured base —
            // the host the request itself goes to, never another
            // (`docs/providers/antigravity.md` *What a provider file says*).
            let access = antigravity::authorize(refresh, &cfg.api_base)?;
            Ok(RequestAuth {
                bearer: Some(access.bearer),
                base: None,
                // The agy CLI's: the backend gates its catalog on it, and
                // answers a model it hides with 404.
                headers: vec![("user-agent".to_string(), antigravity::user_agent())],
                project: Some(access.project),
            })
        }
        AuthScheme::MetaMuse => Ok(RequestAuth::key(
            stored.map(super::meta::authorize).transpose()?,
        )),
        AuthScheme::XaiGrok => {
            let Some(refresh) = stored else {
                return Ok(RequestAuth::default());
            };
            // A plain bearer, the access token itself: xAI's API takes no
            // prefix and no account header beside it. Every mint rotates the
            // refresh token, which is written back under the variable this
            // provider's key is stored under (`docs/providers/xai.md`).
            let access = xai::authorize(refresh, &cfg.api_key_env)?;
            Ok(RequestAuth {
                bearer: Some(access.bearer),
                base: None,
                headers: Vec::new(),
                project: None,
            })
        }
        AuthScheme::GithubCopilot => {
            let Some(oauth) = stored else {
                return Ok(RequestAuth::default());
            };
            let auth = copilot::authorize(oauth)?;
            Ok(RequestAuth {
                bearer: Some(auth.bearer),
                base: Some(auth.api_base),
                headers: Vec::new(),
                project: None,
            })
        }
        AuthScheme::ChatGptCodex => {
            let Some(refresh) = stored else {
                return Ok(RequestAuth::default());
            };
            let access = chatgpt::authorize(refresh)?;
            let mut headers = vec![("user-agent".to_string(), chatgpt::user_agent().to_string())];
            // Absent on a token that carries no auth claims — attach the
            // header conditionally rather than sending an empty account id,
            // which the backend reads as a *different* (invalid) routing hint
            // than sending none.
            if let Some(account) = &access.account_id {
                headers.push(("chatgpt-account-id".to_string(), account.clone()));
            }
            if access.fedramp {
                headers.push(("x-openai-fedramp".to_string(), "true".to_string()));
            }
            Ok(RequestAuth {
                bearer: Some(access.bearer),
                base: None,
                headers,
                project: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_not_signed_in_refusal_names_the_row_that_signs_in() {
        // The sentence points at a `/login` row by its words; a renamed row
        // must not leave it pointing at nothing.
        assert!(
            NOT_SIGNED_IN.contains(crate::app::LoginMethod::Subscription.label()),
            "{NOT_SIGNED_IN}"
        );
    }

    #[test]
    fn an_api_key_provider_resolves_to_its_stored_key_with_no_io() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_key = Some("sk-test".to_string());
        let auth = request_auth(&cfg).unwrap();
        assert_eq!(auth.bearer.as_deref(), Some("sk-test"));
        assert_eq!(auth.base, None, "the configured base stands");
        assert!(auth.headers.is_empty(), "a key implies no identity");
        assert_eq!(
            auth.project, None,
            "only a Cloud Code sign-in names a project"
        );
    }

    #[test]
    fn an_anthropic_key_rides_x_api_key_rather_than_a_bearer() {
        // The Messages API reserves `Authorization` for OAuth and refuses a
        // request that sends both.
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = super::super::WireApi::Anthropic;
        cfg.api_key = Some("sk-ant-test".to_string());
        let auth = request_auth(&cfg).unwrap();
        assert_eq!(auth.bearer, None, "never both");
        assert_eq!(
            auth.headers,
            vec![("x-api-key".to_string(), "sk-ant-test".to_string())]
        );
        // The pair decides: the same key on a chat-completions provider is a
        // bearer exactly as it always was.
        cfg.wire_api = super::super::WireApi::Chat;
        let auth = request_auth(&cfg).unwrap();
        assert_eq!(auth.bearer.as_deref(), Some("sk-ant-test"));
        assert!(auth.headers.is_empty());
    }

    #[test]
    fn an_anthropic_provider_with_no_key_sends_no_header_at_all() {
        // An empty `x-api-key` is a *different* (invalid) credential than
        // none — the `/model` picker builds configs for unkeyed providers.
        let mut cfg = ModelConfig::fallback();
        cfg.wire_api = super::super::WireApi::Anthropic;
        cfg.api_key = None;
        assert_eq!(request_auth(&cfg).unwrap(), RequestAuth::default());
        cfg.api_key = Some(String::new());
        assert_eq!(request_auth(&cfg).unwrap(), RequestAuth::default());
    }

    #[test]
    fn a_subscription_with_no_stored_token_resolves_to_nothing_rather_than_calling_out() {
        // The `/model` picker builds a config per provider, signed in or not.
        // An exchange attempt on an unsigned-in one would hang the fetch on a
        // request that can only fail.
        for scheme in [
            AuthScheme::GithubCopilot,
            AuthScheme::ChatGptCodex,
            AuthScheme::AnthropicConsole,
            AuthScheme::ClaudeProMax,
            AuthScheme::ClineAccount,
            AuthScheme::GoogleAntigravity,
            AuthScheme::XaiGrok,
            AuthScheme::MetaMuse,
        ] {
            let mut cfg = ModelConfig::fallback();
            cfg.auth = scheme;
            cfg.api_key = None;
            assert_eq!(request_auth(&cfg).unwrap(), RequestAuth::default());
            cfg.api_key = Some(String::new());
            assert_eq!(request_auth(&cfg).unwrap(), RequestAuth::default());
        }
    }
}
