//! Two OAuth clients for Anthropic Messages. Console bills an API organisation.
//! Claude Pro/Max uses the unofficial Claude.ai browser flow documented in
//! `docs/providers/claude.md`. The clients share PKCE, the callback listener,
//! response validation and rotation logic. Their grants, token caches and
//! saved credentials remain separate even for identical token strings.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::loopback::{self, CallbackServer, Expected, Pages};
use super::mcp::{form_encode, parse_redirect, pkce_and_state};
use super::{LlmError, Result};
use crate::stream::CancelToken;

/// The OAuth client id Anthropic's own CLI signs in with. There is no
/// third-party registration path for this API, so a client that signs a user
/// in to their own Anthropic account uses it — the same posture
/// `docs/providers/chatgpt.md` documents for Codex's client id.
pub const CLIENT_ID: &str = "41077d10-94b8-4194-be48-d251e9eb21b4";

/// The two clients have different token hosts and grant encodings. Carry the
/// choice from the initial browser URL all the way to the code exchange.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Client {
    Console,
    ProMax,
}

impl Client {
    fn id(self) -> &'static str {
        match self {
            Self::Console => CLIENT_ID,
            Self::ProMax => "9d1c250a-e61b-44d9-88ed-5944d1962f5e",
        }
    }

    fn token_url(self) -> &'static str {
        match self {
            Self::Console => "https://api.anthropic.com/v1/oauth/token",
            Self::ProMax => "https://platform.claude.com/v1/oauth/token",
        }
    }
}

/// Anthropic's hosted callback page, which displays a code to paste. Used as
/// the `redirect_uri` when no loopback port can be bound.
///
/// The `?app=` query string is **part of the registered redirect URI**, not a
/// decoration: an authorize call whose `redirect_uri` drops it is refused
/// with "redirect_uri not supported by client".
pub const HOSTED_REDIRECT_URI: &str =
    "https://platform.claude.com/oauth/code/callback?app=anthropic-cli";

/// What the sign-in asks for. `user:inference` is the one that matters: it is
/// what lets the resulting token call `/v1/messages` at all.
const SCOPES: &str = "user:profile user:inference user:developer";

/// Pi's Claude.ai grant. Approval is on Claude.ai and never creates a key.
const PRO_MAX_SCOPES: &str = "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";

/// Both OAuth clients send this beta on API requests. Only Console
/// sends it on refresh. A pasted API key must never send it.
pub const OAUTH_BETA: &str = "oauth-2025-04-20";

/// The scopes that let a token call the inference API. A token without one of
/// these authenticates fine and then fails every turn.
const INFERENCE_SCOPES: [&str; 4] = [
    "user:inference",
    "user:ccr_inference",
    "org:service_key_inference",
    "workspace:inference",
];

/// How long one token-endpoint call may take.
const OP_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the sign-in page waits for the browser before giving up — the
/// same patience `docs/providers/chatgpt.md`'s flow keeps, and the number its countdown
/// shows.
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(600);

/// The most a token-endpoint response body may buffer.
const BODY_MAX_BYTES: u64 = 64 * 1024;

/// How much of an access token's life is given back before it is re-minted,
/// so a request never leaves with a token that expires in flight.
const REFRESH_SKEW: Duration = Duration::from_secs(300);

/// The fallback cache lifetime when the server omits its expiry. An explicit
/// short lifetime always wins: caching past it would keep sending a dead bearer.
const MIN_CACHE: Duration = Duration::from_secs(60);

/// The environment variable the Console refresh token lives under — the same name
/// `providers.toml` gives the provider's `api_key_env`, pinned here because
/// the rotation write-back cannot ask the provider file.
pub const REFRESH_ENV_VAR: &str = "ANTHROPIC_CONSOLE_REFRESH_TOKEN";

// ---------------------------------------------------------------------------
// The flow's URLs and bodies (pure)
// ---------------------------------------------------------------------------

/// The path the browser comes back to.
const CALLBACK_PATH: &str = "/callback";

/// The loopback `redirect_uri` for a bound port.
#[must_use]
pub fn redirect_uri(port: u16) -> String {
    format!("http://localhost:{port}{CALLBACK_PATH}")
}

/// The authorize URL for an Anthropic Console sign-in.
#[must_use]
pub fn authorize_url(challenge: &str, state: &str, redirect_uri: &str) -> String {
    Client::Console.authorize_url(challenge, state, redirect_uri)
}

impl Client {
    fn authorize_url(self, challenge: &str, state: &str, redirect_uri: &str) -> String {
        let (host, scopes) = match self {
            Self::Console => ("https://platform.claude.com", SCOPES),
            Self::ProMax => ("https://claude.ai", PRO_MAX_SCOPES),
        };
        let mut params = vec![
            ("client_id".to_string(), self.id().to_string()),
            ("response_type".to_string(), "code".to_string()),
            ("redirect_uri".to_string(), redirect_uri.to_string()),
            ("scope".to_string(), scopes.to_string()),
            ("code_challenge".to_string(), challenge.to_string()),
            ("code_challenge_method".to_string(), "S256".to_string()),
            ("state".to_string(), state.to_string()),
        ];
        if self == Self::ProMax {
            params.push(("code".into(), "true".into()));
        }
        format!("{host}/oauth/authorize?{}", form_encode(&params))
    }
}

/// The Console authorization-code grant's body — **form-encoded**, and sent with no
/// `anthropic-beta` header at all.
///
/// The pairing is load-bearing and inverted from the refresh grant below: a
/// beta header on this grant routes it to a handler that implements only the
/// JWT-bearer exchange and refuses an authorization code.
#[must_use]
pub fn code_exchange_body(code: &str, verifier: &str, state: &str, redirect_uri: &str) -> String {
    form_encode(&[
        ("grant_type".to_string(), "authorization_code".to_string()),
        ("code".to_string(), code.to_string()),
        ("code_verifier".to_string(), verifier.to_string()),
        ("client_id".to_string(), CLIENT_ID.to_string()),
        ("redirect_uri".to_string(), redirect_uri.to_string()),
        ("state".to_string(), state.to_string()),
    ])
}

/// The Console refresh grant's body — **JSON**, and sent *with* the
/// [`OAUTH_BETA`] header. See [`code_exchange_body`] for why the two grants
/// disagree.
#[must_use]
pub fn refresh_body(refresh_token: &str) -> serde_json::Value {
    Client::Console.refresh_body(refresh_token)
}

impl Client {
    fn refresh_body(self, refresh_token: &str) -> serde_json::Value {
        serde_json::json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
            "client_id": self.id(),
        })
    }

    fn token_request(self) -> Result<reqwest::blocking::RequestBuilder> {
        Ok(
            super::cached_client(OP_TIMEOUT, super::ClientKind::DirectAuth)?
                .post(self.token_url())
                .header("accept", "application/json"),
        )
    }

    fn code_request(
        self,
        code: &str,
        verifier: &str,
        state: &str,
        redirect_uri: &str,
    ) -> Result<reqwest::blocking::RequestBuilder> {
        let request = self.token_request()?;
        Ok(match self {
            Self::Console => request
                .header("content-type", "application/x-www-form-urlencoded")
                .body(code_exchange_body(code, verifier, state, redirect_uri)),
            Self::ProMax => request.json(&serde_json::json!({
                "grant_type": "authorization_code",
                "client_id": self.id(),
                "code": code,
                "code_verifier": verifier,
                "redirect_uri": redirect_uri,
                "state": state,
            })),
        })
    }

    fn refresh_request(self, presented: &str) -> Result<reqwest::blocking::RequestBuilder> {
        let request = self.token_request()?.json(&self.refresh_body(presented));
        Ok(match self {
            Self::Console => request.header("anthropic-beta", OAUTH_BETA),
            Self::ProMax => request,
        })
    }

    fn exchange(self, request: reqwest::blocking::RequestBuilder) -> Result<TokenSet> {
        let resp = request.send().map_err(|e| LlmError::transport(&e))?;
        let status = resp.status().as_u16();
        let text = read_body(resp);
        if !(200..300).contains(&status) {
            return Err(self.token_failure(status, &text));
        }
        TokenSet::parse(&text)
    }
}

/// What the user pasted, split into its code and the `state` that came with
/// it. Accepts the three shapes the callback can arrive in: a bare code, a
/// whole redirect URL (or its query string), and the `code#state` form the
/// hosted page shows.
///
/// A bare code is accepted deliberately: the exchange sends `state` anyway
/// and the server validates it, so refusing a paste that merely lost its
/// fragment would block a sign-in that is about to succeed.
#[must_use]
pub fn parse_code_input(text: &str) -> Option<(String, Option<String>)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    // The hosted page's own shape, which is not a URL at all — checked first,
    // since a `#` fragment is invisible to a query-string parse.
    if !text.contains('?')
        && let Some((code, state)) = text.split_once('#')
    {
        let code = code.trim();
        let state = state.trim();
        if !code.is_empty() && !code.contains(char::is_whitespace) {
            return Some((
                code.to_string(),
                (!state.is_empty()).then(|| state.to_string()),
            ));
        }
    }
    if let Some(parsed) = parse_redirect(text) {
        return Some(parsed);
    }
    // A bare code. Anything with whitespace in it is not one.
    (!text.contains(char::is_whitespace)).then(|| (text.to_string(), None))
}

/// What a token response carried. `refresh_token` is optional on a refresh —
/// the server re-sends it only when it rotated — so a missing one means "keep
/// the one you have" rather than "you have none".
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TokenSet {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Seconds of life, from which the cache lifetime is computed.
    #[serde(default)]
    pub expires_in: Option<u64>,
    /// The space-delimited scope list the token actually carries.
    #[serde(default)]
    pub scope: Option<String>,
    /// The organisation the usage bills to, for the sign-in confirmation.
    #[serde(default)]
    pub organization: Option<Named>,
}

/// A `{uuid, name}` object the token response carries for the organisation
/// (and, unused here, the account and workspace).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Named {
    #[serde(default)]
    pub name: Option<String>,
}

impl TokenSet {
    /// Parse a token response.
    ///
    /// # Errors
    /// A body that isn't an object, or that carries no access token, is a
    /// decode error — there is nothing to authenticate with either way.
    pub fn parse(body: &str) -> Result<Self> {
        // A type mismatch can quote the private value in serde's error.
        let parsed: Self = serde_json::from_str(body)
            .map_err(|_| LlmError::Decode("Anthropic returned an invalid token response".into()))?;
        if parsed.access_token.as_ref().is_none_or(|t| t.is_empty()) {
            return Err(LlmError::Decode(
                "Anthropic returned no access token".to_string(),
            ));
        }
        Ok(parsed)
    }

    /// The scope list, split.
    #[must_use]
    pub fn scopes(&self) -> Vec<&str> {
        self.scope
            .as_deref()
            .unwrap_or_default()
            .split_whitespace()
            .collect()
    }
}

/// Can a token carrying `scopes` call the Messages API?
///
/// An **empty** list passes: some responses omit `scope` entirely, and
/// absence is not evidence of a bad token. A non-empty list without an
/// inference scope is, though — and catching it here turns a sign-in that
/// granted the wrong reach into an error at the moment it happened rather
/// than an authentication failure at the first turn.
#[must_use]
pub fn scopes_allow_inference(scopes: &[&str]) -> bool {
    scopes.is_empty() || scopes.iter().any(|s| INFERENCE_SCOPES.contains(s))
}

/// How long an access token with `expires_in` seconds of life may be cached.
/// `REFRESH_SKEW` comes off the end. Short-lived tokens retain at most half
/// their advertised life, so the fallback never extends an explicit expiry.
#[must_use]
pub fn cache_lifetime(expires_in: Option<u64>) -> Duration {
    let Some(secs) = expires_in else {
        // A token that doesn't say: trust it for a conservative single minute
        // rather than forever.
        return MIN_CACHE;
    };
    let lifetime = Duration::from_secs(secs);
    lifetime
        .saturating_sub(REFRESH_SKEW)
        .max(MIN_CACHE.min(lifetime / 2))
}

/// Explain a sign-in, refresh, or request failure in terms the user can act
/// on. The wire bodies name an error code and little a user can do with it,
/// and the several ways an Anthropic credential can be refused each need a
/// different answer.
#[must_use]
pub fn auth_advice(status: u16, body: &str) -> Option<String> {
    Client::Console.advice(status, body)
}

/// Explain a refusal without directing a subscriber to Console billing.
pub(super) fn pro_max_advice(status: u16, body: &str) -> Option<String> {
    Client::ProMax.advice(status, body)
}

/// OAuth error bodies use a string, while Messages nests the type or code.
/// Ignore the rest of the response, including any echoed request data.
fn error_code(body: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Response {
        error: Error,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Error {
        Name(String),
        Detail {
            r#type: Option<String>,
            code: Option<String>,
        },
    }
    match serde_json::from_str::<Response>(body).ok()?.error {
        Error::Name(name) => Some(name),
        Error::Detail { r#type, code } => r#type.or(code),
    }
}

impl Client {
    fn advice(self, status: u16, body: &str) -> Option<String> {
        let lower = body.to_ascii_lowercase();
        if lower.contains("oauth authentication is currently not supported")
            || lower.contains("oauth authentication is currently not allowed")
        {
            return Some(
                match self {
                    Self::ProMax => {
                        "Anthropic refused third-party Claude Pro/Max access — switch \
                    providers with /model or choose an API key in /login."
                    }
                    Self::Console => {
                        "Anthropic refused this OAuth credential — sign in again with \
                    /login, or use an Anthropic API key instead (/login → Sign in with an API key)."
                    }
                }
                .to_string(),
            );
        }
        if lower.contains("enforced_spend_limit_reached")
            || (self == Self::ProMax && (status == 402 || lower.contains("extra usage")))
        {
            return Some(
                match self {
                    Self::ProMax => {
                        "check Claude Pro/Max extra usage and spending limits in /usage, \
                    or switch provider with /model."
                    }
                    Self::Console => {
                        "this account has reached its Anthropic spend limit — raise it \
                    in the Console, or switch provider with /model."
                    }
                }
                .to_string(),
            );
        }
        let advice = match (status, error_code(body).as_deref()) {
            (401, _) | (_, Some("invalid_grant" | "invalid_token" | "authentication_error")) => {
                "your Anthropic sign-in is no longer valid — run /login and sign in again."
            }
            (403, _) | (_, Some("permission_error")) => match self {
                Self::ProMax => {
                    "Claude Pro/Max access was refused — check your Claude \
                    account or switch provider with /model."
                }
                Self::Console => {
                    "this Anthropic credential isn't allowed to make that \
                    request — check the account's API access in the Console."
                }
            },
            (429, _) => {
                "Anthropic is rate-limiting this account — wait for the limit to \
                reset, or switch provider with /model."
            }
            _ => return None,
        };
        Some(advice.to_string())
    }
}

// ---------------------------------------------------------------------------
// The access-token cache (boundary state)
// ---------------------------------------------------------------------------

/// One minted access token.
#[derive(Debug, Clone)]
pub struct Access {
    /// The bearer the request carries.
    pub bearer: String,
    /// The scopes it turned out to carry.
    pub scopes: Vec<String>,
    /// The organisation the usage bills to, when the response named one.
    pub organization: Option<String>,
}

/// A cached [`Access`] and when it stops being usable.
#[derive(Debug, Clone)]
struct Cached {
    access: Access,
    until: Instant,
}

/// Each client owns its cache, including the lock that serializes requests
/// using a potentially single-use refresh token. Cache hits and logout never
/// wait on the network.
#[derive(Default)]
pub(super) struct TokenCache {
    gate: Mutex<()>,
    state: Mutex<TokenState>,
}

static CONSOLE_TOKENS: LazyLock<TokenCache> = LazyLock::new(TokenCache::default);
pub(super) static PRO_MAX_TOKENS: LazyLock<TokenCache> = LazyLock::new(TokenCache::default);

#[derive(Default)]
struct TokenState {
    access: HashMap<String, Cached>,
    rotations: HashMap<String, String>,
    /// Only one exchange can hold the gate. A sign-in or logout can retire
    /// that exchange by clearing this slot while its request is out.
    refreshing: Option<String>,
}

impl TokenState {
    fn live<'a>(&'a self, stored: &'a str) -> &'a str {
        self.rotations.get(stored).map_or(stored, String::as_str)
    }

    fn note_rotation(&mut self, stored: &str, presented: &str, rotated: &str) {
        // Repoint every retired alias so old and rebuilt configs both reach
        // the newest refresh token in a single lookup.
        for target in self.rotations.values_mut() {
            if target == presented {
                *target = rotated.to_string();
            }
        }
        self.rotations
            .insert(stored.to_string(), rotated.to_string());
        if presented != stored {
            self.rotations
                .insert(presented.to_string(), rotated.to_string());
        }
    }

    fn remember(&mut self, key: String, access: &Access, start: Instant, lifetime: Duration) {
        let now = Instant::now();
        self.access.retain(|_, entry| entry.until > now);
        if let Some(until) = start.checked_add(lifetime)
            && until > now
        {
            self.access.insert(
                key,
                Cached {
                    access: access.clone(),
                    until,
                },
            );
        }
    }

    fn forget(&mut self, token: &str) {
        let current = self.live(token).to_owned();
        if self.refreshing.as_ref() == Some(&current) {
            self.refreshing = None;
        }
        self.rotations.retain(|_, target| target != &current);
        self.access.remove(&current);
    }
}

impl TokenCache {
    fn state(&self) -> std::sync::MutexGuard<'_, TokenState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cached_access(&self, key: &str) -> Option<Access> {
        let state = self.state();
        let entry = state.access.get(state.live(key))?;
        (entry.until > Instant::now()).then(|| entry.access.clone())
    }

    /// A late 401 for a catalog lookup can arrive after another request
    /// refreshed. Only drop the bearer that was actually rejected.
    pub(super) fn reject_access(&self, token: &str, bearer: &str) {
        let mut state = self.state();
        let current = state.live(token).to_owned();
        if state
            .access
            .get(&current)
            .is_some_and(|c| c.access.bearer == bearer)
        {
            state.access.remove(&current);
        }
    }

    pub(super) fn same_chain(&self, a: &str, b: &str) -> bool {
        let state = self.state();
        state.live(a) == state.live(b)
    }

    pub(super) fn forget(&self, token: &str) {
        self.state().forget(token);
    }
}

pub(super) fn same_chain(a: &str, b: &str) -> bool {
    CONSOLE_TOKENS.same_chain(a, b)
}

/// Where a rotated refresh token is written back. Set once at the boundary
/// (`tui::models`), because the rotation happens deep on a backend thread.
fn store_path() -> &'static Mutex<Option<PathBuf>> {
    static PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
    &PATH
}

/// Tell this module where the `.env` key store lives, so a rotated refresh
/// token can be persisted. Boundary-only; called once at startup.
pub fn set_store_path(path: impl Into<PathBuf>) {
    if let Ok(mut slot) = store_path().lock() {
        *slot = Some(path.into());
    }
}

/// Drop any cached access token minted from `refresh_token`. Signing in again
/// is how a user recovers from a token the server has stopped honouring, so
/// the cached one must not outlive the sign-in that replaced it.
pub fn forget(refresh_token: &str) {
    CONSOLE_TOKENS.forget(refresh_token);
}

// ---------------------------------------------------------------------------
// The sign-in flow and the token mint (boundary — real HTTP and a listener)
// ---------------------------------------------------------------------------

/// Bound the token response before parsing it.
fn read_body(resp: reqwest::blocking::Response) -> String {
    let mut body = String::new();
    let _ = resp.take(BODY_MAX_BYTES).read_to_string(&mut body);
    body
}

impl Client {
    /// A token endpoint can echo a code or credential in its error text.
    /// Report only recognized advice and the status.
    fn token_failure(self, status: u16, body: &str) -> LlmError {
        LlmError::Api {
            status,
            body: self.advice(status, body).unwrap_or_else(|| {
                "Anthropic could not complete sign-in — try /login again.".into()
            }),
        }
    }
}

/// What the browser is told at the end of the sign-in.
const PAGES: Pages = Pages {
    received: "Signed in to Anthropic",
    restart: "/login",
};

/// The sign-in page's live state, reported as the flow runs.
pub struct Signin {
    client: Client,
    /// The URL to open — shown on the page and copyable.
    pub url: String,
    /// The callback the browser comes back to, when a port was free. Without
    /// one the flow uses Anthropic's hosted callback page, which shows a code
    /// to paste instead.
    callback: Option<CallbackServer>,
    /// The PKCE verifier the exchange redeems the code with.
    verifier: String,
    /// The `state` the callback must echo — a value of its own here, not the
    /// verifier: putting the verifier in the URL would publish the secret the
    /// challenge exists to keep.
    state: String,
    /// The redirect URI the exchange must repeat verbatim.
    redirect_uri: String,
}

impl Signin {
    /// Whether the browser will come back on its own. `false` means the user
    /// has a code to bring back by hand.
    #[must_use]
    pub fn is_loopback(&self) -> bool {
        self.callback.is_some()
    }
}

/// Open the loopback listener (when a port is free) and build the URL to send
/// the user to. The caller shows [`Signin::url`], then blocks in
/// [`await_callback`].
///
/// Unlike OpenAI's flow this takes **any** port — this client is not pinned
/// to an allow-listed pair — so a bound port is the normal case and the
/// hosted page is a fallback rather than a failure.
///
/// # Errors
/// The system's random source failing — the PKCE verifier and the state are
/// never made from anything weaker.
pub fn begin_signin() -> Result<Signin> {
    begin(Client::Console)
}

/// Start the unofficial Claude.ai browser flow for Pro/Max subscribers.
/// Port 53692 is preferred for SSH forwarding. Another free port works too.
///
/// # Errors
/// Returns an error if secure randomness or a loopback listener is unavailable.
pub fn begin_pro_max_signin() -> Result<Signin> {
    begin(Client::ProMax)
}

fn begin(client: Client) -> Result<Signin> {
    let (verifier, challenge, state) = pkce_and_state().map_err(LlmError::Http)?;
    let callback = match client {
        Client::Console => CallbackServer::bind(&[0, 0, 0], CALLBACK_PATH).ok(),
        Client::ProMax => Some(CallbackServer::bind(&[53692, 0, 0], CALLBACK_PATH).map_err(
            |e| LlmError::Http(format!("couldn't start the Claude sign-in callback — {e}")),
        )?),
    };
    let redirect_uri = callback.as_ref().map_or_else(
        || HOSTED_REDIRECT_URI.to_string(),
        |callback| redirect_uri(callback.port),
    );
    Ok(Signin {
        client,
        url: client.authorize_url(&challenge, &state, &redirect_uri),
        callback,
        verifier,
        state,
        redirect_uri,
    })
}

/// Wait for the browser's callback, then redeem the code. Returns the refresh
/// token to store and the access token it came with.
///
/// # Errors
/// A cancelled flow, a timeout, a `state` that doesn't match, a token
/// exchange Anthropic refused, or a token without an inference scope.
pub fn await_callback(signin: &Signin, cancel: &CancelToken) -> Result<(String, Access)> {
    let Some(callback) = signin.callback.as_ref() else {
        return Err(LlmError::Http(
            "no loopback port was free — paste the code from the browser instead".to_string(),
        ));
    };
    let code = wait_for_code(callback, &signin.state, cancel)?;
    // The listener has already validated the state and decoded the code.
    signin
        .client
        .exchange_code(&code, &signin.verifier, &signin.state, &signin.redirect_uri)
}

/// Redeem a Console authorization code for tokens.
///
/// # Errors
/// A mismatched `state`, a refusal from the token endpoint, or a token whose
/// scopes cannot reach the inference API.
pub fn redeem(
    input: &str,
    verifier: &str,
    state: &str,
    redirect_uri: &str,
) -> Result<(String, Access)> {
    let (code, pasted_state) = parse_code_input(input)
        .ok_or_else(|| LlmError::Decode("that isn't an authorization code".to_string()))?;
    if let Some(pasted) = pasted_state.filter(|s| !s.is_empty())
        && pasted != state
    {
        return Err(LlmError::Http(
            "the callback's state doesn't match — start the sign-in again".to_string(),
        ));
    }
    Client::Console.exchange_code(&code, verifier, state, redirect_uri)
}

impl Client {
    fn exchange_code(
        self,
        code: &str,
        verifier: &str,
        state: &str,
        redirect_uri: &str,
    ) -> Result<(String, Access)> {
        let start = Instant::now();
        let tokens = self.exchange(self.code_request(code, verifier, state, redirect_uri)?)?;
        self.signed_in(tokens, start)
    }

    fn signed_in(self, tokens: TokenSet, start: Instant) -> Result<(String, Access)> {
        let access = access_from(&tokens)?;
        let refresh = tokens
            .refresh_token
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                // Without one the session dies at the first token expiry with no
                // way back but another sign-in — better said now.
                LlmError::Decode("Anthropic returned no refresh token — sign in again".to_string())
            })?;
        if self == Self::ProMax {
            let mut state = PRO_MAX_TOKENS.state();
            state.forget(&refresh);
            state.remember(
                refresh.clone(),
                &access,
                start,
                cache_lifetime(tokens.expires_in),
            );
        }
        Ok((refresh, access))
    }
}

/// Block until this sign-in's callback arrives, answering the browser either
/// way — the shared loopback's rules (`llm::loopback`): a request without
/// this sign-in's `state` is turned away and the wait goes on, Anthropic's
/// own refusal ends it with the reason, and Esc is honoured promptly.
fn wait_for_code(callback: &CallbackServer, state: &str, cancel: &CancelToken) -> Result<String> {
    let expected = Expected {
        state,
        issuer: None,
        iss_required: false,
    };
    Ok(loopback::wait_for_code(
        callback,
        &expected,
        &PAGES,
        AUTH_TIMEOUT,
        None,
        cancel,
    )?)
}

/// The [`Access`] a token response describes, refusing one that cannot reach
/// the inference API.
fn access_from(tokens: &TokenSet) -> Result<Access> {
    let bearer = tokens
        .access_token
        .clone()
        .ok_or_else(|| LlmError::Decode("Anthropic returned no access token".to_string()))?;
    let scopes = tokens.scopes();
    if !scopes_allow_inference(&scopes) {
        return Err(LlmError::Decode(
            "that sign-in cannot reach the Claude API — it granted no inference scope. \
             Sign in again from the /login page."
                .to_string(),
        ));
    }
    Ok(Access {
        bearer,
        scopes: scopes.iter().map(|s| (*s).to_string()).collect(),
        organization: tokens
            .organization
            .as_ref()
            .and_then(|o| o.name.clone())
            .filter(|n| !n.trim().is_empty()),
    })
}

/// The Console access token to authenticate with, minted from `refresh_token` and
/// cached until shortly before its own expiry. Boundary code — one HTTP round
/// trip on a cache miss, none on a hit.
///
/// A rotated refresh token is written back to the key store before this
/// returns: Anthropic may retire the one just used, and leaving the retired
/// value on disk turns the next launch into a forced re-login.
///
/// # Errors
/// A refresh Anthropic refused, or a transport failure.
pub fn authorize(refresh_token: &str) -> Result<Access> {
    CONSOLE_TOKENS.authorize_with(refresh_token, REFRESH_ENV_VAR, |token| {
        Client::Console.exchange(Client::Console.refresh_request(token)?)
    })
}

pub(super) fn authorize_pro_max(refresh_token: &str, key: &str) -> Result<Access> {
    PRO_MAX_TOKENS.authorize_with(refresh_token, key, |token| {
        Client::ProMax.exchange(Client::ProMax.refresh_request(token)?)
    })
}

impl TokenCache {
    /// Keep the transport replaceable for offline rotation and concurrency tests.
    fn authorize_with(
        &self,
        refresh_token: &str,
        key: &str,
        refresh: impl FnOnce(&str) -> Result<TokenSet>,
    ) -> Result<Access> {
        if let Some(access) = self.cached_access(refresh_token) {
            return Ok(access);
        }
        let _refresh = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        // A worker holding the gate before us may already have rotated.
        if let Some(access) = self.cached_access(refresh_token) {
            return Ok(access);
        }
        let presented = {
            let mut state = self.state();
            let token = state.live(refresh_token).to_owned();
            state.refreshing = Some(token.clone());
            token
        };
        let start = Instant::now();
        let result = refresh(&presented).and_then(|tokens| {
            let access = access_from(&tokens)?;
            let rotated = tokens
                .refresh_token
                .filter(|t| !t.is_empty() && *t != presented);
            if let Some(new) = &rotated {
                persist_refresh(key, new, &[refresh_token, &presented]);
            }
            Ok((access, rotated, cache_lifetime(tokens.expires_in)))
        });
        let mut state = self.state();
        let replaced = state.refreshing.take().is_none();
        let (access, rotated, lifetime) = result?;
        // An active config can still hold a retired token. Keep the chain,
        // even when a new login or logout invalidated the in-flight bearer.
        if let Some(new) = &rotated {
            state.note_rotation(refresh_token, &presented, new);
        }
        if !replaced {
            state.access.remove(&presented);
            state.remember(rotated.unwrap_or(presented), &access, start, lifetime);
        }
        Ok(access)
    }
}

/// Write a rotated refresh token back into the `.env` key store, in place
/// — [`persist_refresh_to`] at the store the boundary named. Best-effort: a
/// store we cannot write still leaves a working session, and the failure
/// surfaces as a re-login at the next launch rather than a mid-turn error
/// the user can do nothing about.
fn persist_refresh(key: &str, rotated: &str, chain: &[&str]) {
    let Some(path) = store_path().lock().ok().and_then(|p| p.clone()) else {
        return;
    };
    persist_refresh_to(&path, key, rotated, chain);
}

/// Keep a rotation only while its source still resolves. A later sign-in
/// or logout wins (`docs/providers/logout.md`).
fn persist_refresh_to(path: &std::path::Path, key: &str, rotated: &str, chain: &[&str]) -> bool {
    super::EnvFile::rotate(
        path,
        key,
        rotated,
        |held| chain.contains(&held),
        |name| std::env::var(name).ok(),
    )
}

/// What the sign-in confirmation names beside the provider: the organisation
/// the usage will bill to. That is the question this flow leaves open — a
/// user with several Anthropic orgs has just picked one in a browser — where
/// the two subscription flows leave the *plan* open instead.
#[must_use]
pub fn plan_label(access: &Access) -> Option<String> {
    access.organization.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One raw request to the callback port, the reply read whole.
    fn browser_hit(port: u16, target: &str) -> String {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream
            .write_all(format!("GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .unwrap();
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        reply
    }

    /// The browser sign-in comes back through the shared loopback
    /// (`llm::loopback`): a request without this sign-in's `state` — none at
    /// all, or another attempt's — is turned away and the wait goes on, where
    /// the old loop redeemed a stateless code and failed the sign-in on a
    /// stale tab; the code that does carry it is taken.
    #[test]
    fn the_callback_takes_only_this_sign_ins_code() {
        let callback = CallbackServer::bind(&[0], CALLBACK_PATH).expect("bind");
        let port = callback.port;
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(wait_for_code(&callback, "st", &CancelToken::new()));
        });
        let stateless = browser_hit(port, "/callback?code=forged");
        assert!(stateless.starts_with("HTTP/1.1 400"), "{stateless}");
        let stale = browser_hit(port, "/callback?code=forged&state=old");
        assert!(stale.starts_with("HTTP/1.1 400"), "{stale}");
        assert!(
            done_rx
                .recv_timeout(std::time::Duration::from_millis(200))
                .is_err(),
            "a stray request ended the sign-in"
        );
        let page = browser_hit(port, "/callback?code=real&state=st");
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        let code = done_rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("answered")
            .expect("the code");
        assert_eq!(code, "real");
    }

    /// Declining on the consent page ends the sign-in at once with the
    /// reason, instead of the whole wait for a code that never comes.
    #[test]
    fn a_declined_sign_in_ends_with_its_reason() {
        let callback = CallbackServer::bind(&[0], CALLBACK_PATH).expect("bind");
        let port = callback.port;
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(wait_for_code(&callback, "st", &CancelToken::new()));
        });
        let _ = browser_hit(port, "/callback?error=access_denied&state=st");
        let result = done_rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("answered");
        assert!(
            matches!(&result, Err(LlmError::Http(why)) if why.contains("access_denied")),
            "{result:?}"
        );
    }

    #[test]
    fn claude_pro_max_browser_uses_claude_ai_with_a_private_verifier() {
        let signin = begin_pro_max_signin().unwrap();
        let url = reqwest::Url::parse(&signin.url).unwrap();
        assert_eq!(url.origin().ascii_serialization(), "https://claude.ai");
        assert_eq!(url.path(), "/oauth/authorize");
        let query: HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["client_id"], "9d1c250a-e61b-44d9-88ed-5944d1962f5e");
        assert_eq!(query["code"], "true");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(!query["code_challenge"].is_empty());
        assert_eq!(query["state"], signin.state);
        assert!(!signin.url.contains(&signin.verifier));
        assert_eq!(
            query["redirect_uri"],
            redirect_uri(signin.callback.as_ref().unwrap().port)
        );
        let scopes: Vec<_> = query["scope"].split_whitespace().collect();
        assert!(scopes.contains(&"user:inference"));
        assert!(scopes.contains(&"user:sessions:claude_code"));
        assert!(!scopes.contains(&"user:developer"));
    }

    #[test]
    fn claude_pro_max_exchanges_the_code_and_refreshes_with_json() {
        let uri = "http://localhost:53692/callback";
        let client_id = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
        let read_grant = |request: reqwest::blocking::RequestBuilder| {
            let request = request.build().unwrap();
            assert_eq!(request.method(), "POST");
            assert_eq!(
                request.url().as_str(),
                "https://platform.claude.com/v1/oauth/token"
            );
            assert_eq!(request.headers()["content-type"], "application/json");
            assert!(!request.headers().contains_key("anthropic-beta"));
            serde_json::from_slice::<serde_json::Value>(request.body().unwrap().as_bytes().unwrap())
                .expect("JSON grant")
        };
        let grant = read_grant(
            Client::ProMax
                .code_request("CODE", "VER", "STATE", uri)
                .unwrap(),
        );
        assert_eq!(
            grant,
            serde_json::json!({
                "grant_type": "authorization_code", "code": "CODE", "code_verifier": "VER",
                "client_id": client_id, "redirect_uri": uri, "state": "STATE"
            })
        );
        assert_eq!(
            read_grant(Client::ProMax.refresh_request("RT").unwrap()),
            serde_json::json!({
                "grant_type": "refresh_token", "client_id": client_id, "refresh_token": "RT"
            })
        );
    }

    #[test]
    fn claude_pro_max_never_uses_the_console_bearer_or_its_rotation_chain() {
        let original = "two-clients-same-refresh";
        authorize_with(original, |_| Ok(cache_test_tokens("console-next"))).unwrap();
        let subscription = PRO_MAX_TOKENS
            .authorize_with(original, "CLAUDE_PRO_MAX_REFRESH_TOKEN", |presented| {
                assert_eq!(presented, original);
                Ok(cache_test_tokens("subscription-next"))
            })
            .unwrap();
        assert_eq!(subscription.bearer, "access-for-subscription-next");
        use crate::llm::{AuthScheme, auth};
        auth::forget_removed(
            AuthScheme::ClaudeProMax,
            "subscription-next",
            Some(original),
        );
        assert!(PRO_MAX_TOKENS.cached_access(original).is_some());
        auth::forget_removed(AuthScheme::ClaudeProMax, "subscription-next", None);
        assert!(PRO_MAX_TOKENS.cached_access(original).is_none());
        assert_eq!(CONSOLE_TOKENS.state().live(original), "console-next");
        assert!(CONSOLE_TOKENS.cached_access(original).is_some());
        forget(original);
    }

    #[test]
    fn claude_pro_max_uses_the_login_bearer_and_subscription_headers_for_requests() {
        use crate::llm::{ModelConfig, WireApi, auth};
        let key = "claude-pro-max-redeemed";
        let cfg = ModelConfig {
            api_key: Some(key.to_string()),
            auth: crate::llm::AuthScheme::ClaudeProMax,
            wire_api: WireApi::Anthropic,
            ..ModelConfig::fallback()
        };
        Client::ProMax
            .signed_in(cache_test_tokens(key), Instant::now())
            .unwrap();
        assert!(PRO_MAX_TOKENS.cached_access(key).is_some());
        let auth = auth::request_auth(&cfg).unwrap();
        assert_eq!(
            auth.bearer.as_deref(),
            Some("access-for-claude-pro-max-redeemed")
        );
        let headers: HashMap<_, _> = auth.headers.into_iter().collect();
        assert_eq!(
            headers["anthropic-beta"],
            "claude-code-20250219,oauth-2025-04-20"
        );
        assert!(headers["user-agent"].starts_with("claude-cli/"));
        assert_eq!(headers["x-app"], "cli");
        assert!(!headers.contains_key("x-api-key"));
        auth::forget(cfg.auth, key);
        assert!(PRO_MAX_TOKENS.cached_access(key).is_none());
    }

    #[test]
    fn claude_pro_max_rotation_writes_only_the_subscriptions_variable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let key = "CLAUDE_PRO_MAX_REFRESH_TOKEN";
        std::fs::write(
            &path,
            format!("{REFRESH_ENV_VAR}=console-token\n{key}=original\n"),
        )
        .unwrap();
        assert!(persist_refresh_to(&path, key, "new", &["original"]));
        let saved = crate::llm::EnvFile::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(saved.get(key), Some("new"));
        assert_eq!(saved.get(REFRESH_ENV_VAR), Some("console-token"));
        assert!(!persist_refresh_to(&path, key, "late", &["original"]));
    }

    #[test]
    fn claude_pro_max_rejected_bearer_is_evicted_but_the_latest_refresh_token_survives() {
        let key = "pro-max-expired";
        PRO_MAX_TOKENS
            .authorize_with(key, "CLAUDE_PRO_MAX_REFRESH_TOKEN", |_| {
                Ok(cache_test_tokens("pro-max-newest"))
            })
            .unwrap();
        PRO_MAX_TOKENS.reject_access(key, "access-for-pro-max-newest");
        assert!(PRO_MAX_TOKENS.cached_access(key).is_none());
        assert_eq!(PRO_MAX_TOKENS.state().live(key), "pro-max-newest");
        PRO_MAX_TOKENS.forget(key);
    }

    #[test]
    fn claude_pro_max_token_failures_do_not_echo_credentials_or_codes() {
        let error = Client::ProMax.token_failure(400, r#"{"message":"token=private-value"}"#);
        assert!(!error.to_string().contains("private-value"));
    }

    #[test]
    fn claude_pro_max_malformed_tokens_do_not_echo_private_fields() {
        let error = TokenSet::parse(r#"{"access_token":"bearer","expires_in":"private-value"}"#)
            .unwrap_err();
        assert!(!error.to_string().contains("private-value"), "{error}");
    }

    /// A loopback HTTP response that can change the cached credential
    /// after a request has left, before its answer comes back.
    fn answer_once(reply: impl FnOnce(String) -> String + Send + 'static) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut request).unwrap(), 0);
            }
            let size = request
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .map_or(0, |size| size.parse().unwrap());
            reader.read_exact(&mut vec![0; size]).unwrap();
            let response = reply(request);
            write!(
                stream,
                "HTTP/1.1 {response}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        url
    }

    #[test]
    fn claude_pro_max_token_requests_do_not_follow_redirects() {
        let (client, request) = Client::ProMax
            .refresh_request("refresh")
            .unwrap()
            .build_split();
        let mut request = request.unwrap();
        let url = answer_once(|_| "307 Temporary Redirect\r\nLocation: /elsewhere".into());
        *request.url_mut() = url.parse().unwrap();
        let response = client
            .execute(request)
            .expect("return the redirect to the caller");
        assert_eq!(response.status(), 307);
    }

    #[test]
    fn claude_pro_max_late_401_cannot_retire_a_new_bearer() {
        use crate::llm::{AuthScheme, ModelConfig, WireApi, models::fetch_models};
        let key = "pro-max-before-concurrent-login";
        Client::ProMax
            .signed_in(cache_test_tokens(key), Instant::now())
            .unwrap();
        let url = answer_once(move |headers| {
            assert!(headers.contains("Bearer access-for-pro-max-before-concurrent-login"));
            let tokens = TokenSet {
                access_token: Some("fresh".into()),
                ..cache_test_tokens(key)
            };
            Client::ProMax.signed_in(tokens, Instant::now()).unwrap();
            "401 Unauthorized".into()
        });
        let cfg = ModelConfig {
            auth: AuthScheme::ClaudeProMax,
            wire_api: WireApi::Anthropic,
            api_base: url.clone(),
            api_model_base: url,
            api_key: Some(key.into()),
            ..ModelConfig::fallback()
        };
        assert!(matches!(
            fetch_models(&cfg, &CancelToken::new()),
            Err(LlmError::Api { status: 401, .. })
        ));
        assert_eq!(
            PRO_MAX_TOKENS
                .cached_access(key)
                .map(|a| a.bearer)
                .as_deref(),
            Some("fresh")
        );
        PRO_MAX_TOKENS.forget(key);
    }

    #[test]
    fn the_authorize_url_is_the_console_flow_with_pkce() {
        let url = authorize_url("CHAL", "STATE", "http://localhost:5000/callback");
        assert!(
            url.starts_with("https://platform.claude.com/oauth/authorize?"),
            "{url}"
        );
        assert!(url.contains(&format!("client_id={CLIENT_ID}")), "{url}");
        assert!(url.contains("response_type=code"), "{url}");
        assert!(url.contains("code_challenge=CHAL"), "{url}");
        assert!(url.contains("code_challenge_method=S256"), "{url}");
        assert!(url.contains("state=STATE"), "{url}");
        assert!(
            url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A5000%2Fcallback"),
            "{url}"
        );
        assert!(url.contains("user%3Ainference"), "the scope that matters");
    }

    #[test]
    fn the_state_is_never_the_verifier() {
        // Putting the verifier in the URL would publish the one secret the
        // challenge exists to keep.
        let signin = begin_signin().expect("a port, or the hosted fallback");
        assert_ne!(signin.state, signin.verifier);
        assert!(!signin.url.contains(&signin.verifier), "verifier leaked");
        assert!(signin.url.contains(&signin.state));
    }

    #[test]
    fn the_hosted_redirect_keeps_its_query_string() {
        // The `?app=` is part of the registered redirect URI: an authorize
        // call that drops it is refused before the exchange ever runs.
        assert!(HOSTED_REDIRECT_URI.contains("?app="));
        let url = authorize_url("c", "s", HOSTED_REDIRECT_URI);
        assert!(url.contains("%3Fapp%3D"), "{url}");
    }

    #[test]
    fn console_keeps_its_own_token_endpoint_and_grant_headers() {
        let code = Client::Console
            .code_request("CODE", "VER", "STATE", "redirect")
            .unwrap()
            .build()
            .unwrap();
        let refresh = Client::Console
            .refresh_request("RT")
            .unwrap()
            .build()
            .unwrap();
        for request in [&code, &refresh] {
            assert_eq!(
                request.url().as_str(),
                "https://api.anthropic.com/v1/oauth/token"
            );
        }
        assert_eq!(
            code.headers()["content-type"],
            "application/x-www-form-urlencoded"
        );
        assert!(!code.headers().contains_key("anthropic-beta"));
        assert_eq!(refresh.headers()["content-type"], "application/json");
        assert_eq!(refresh.headers()["anthropic-beta"], OAUTH_BETA);
    }

    #[test]
    fn the_code_exchange_is_form_encoded() {
        // Form for the code, JSON for the refresh — swapping either routes
        // the request to a handler that refuses it.
        let body = code_exchange_body("CODE", "VER", "STATE", "http://localhost:1/callback");
        assert!(body.contains("grant_type=authorization_code"), "{body}");
        assert!(body.contains("&code=CODE"), "{body}");
        assert!(body.contains("&code_verifier=VER"), "{body}");
        assert!(body.contains("&state=STATE"), "{body}");
        assert!(body.contains(&format!("&client_id={CLIENT_ID}")), "{body}");
        assert!(
            body.contains("&redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcallback"),
            "{body}"
        );
    }

    #[test]
    fn the_refresh_grant_is_json() {
        let body = refresh_body("RT");
        assert_eq!(body["grant_type"], "refresh_token");
        assert_eq!(body["refresh_token"], "RT");
        assert_eq!(body["client_id"], CLIENT_ID);
        // No scope list on this grant — the token keeps what it was minted
        // with.
        assert!(body.get("scope").is_none());
    }

    #[test]
    fn a_code_arrives_bare_as_a_url_or_as_the_hosted_pages_fragment() {
        assert_eq!(parse_code_input("abc123"), Some(("abc123".into(), None)));
        assert_eq!(
            parse_code_input("http://localhost:1/callback?code=abc&state=xyz"),
            Some(("abc".into(), Some("xyz".into())))
        );
        // The hosted page's own shape, which is not a URL at all.
        assert_eq!(
            parse_code_input("abc#xyz"),
            Some(("abc".into(), Some("xyz".into())))
        );
        assert_eq!(
            parse_code_input("  abc#xyz  "),
            Some(("abc".into(), Some("xyz".into())))
        );
        assert_eq!(parse_code_input(""), None);
        assert_eq!(parse_code_input("   "), None);
        assert_eq!(parse_code_input("not a code"), None);
    }

    #[test]
    fn a_bare_code_is_accepted_rather_than_refused_for_its_missing_fragment() {
        // The exchange sends `state` anyway and the server validates it, so
        // refusing a paste that lost its fragment blocks a sign-in that is
        // about to succeed.
        let (code, state) = parse_code_input("justthecode").expect("a code");
        assert_eq!(code, "justthecode");
        assert_eq!(state, None);
    }

    #[test]
    fn a_token_without_an_inference_scope_is_refused_at_the_sign_in() {
        assert!(scopes_allow_inference(&["user:profile", "user:inference"]));
        assert!(scopes_allow_inference(&["workspace:inference"]));
        assert!(!scopes_allow_inference(&["user:profile", "user:developer"]));
        // Absence of a scope list is not evidence of a bad token.
        assert!(scopes_allow_inference(&[]));
    }

    #[test]
    fn a_token_response_parses_and_a_bodyless_one_fails() {
        let tokens = TokenSet::parse(
            r#"{"access_token":"at","refresh_token":"rt","expires_in":3600,
                "token_type":"Bearer","scope":"user:inference user:profile",
                "organization":{"uuid":"o","name":"Acme"},
                "account":{"uuid":"a","email_address":"x@y.z"}}"#,
        )
        .unwrap();
        assert_eq!(tokens.access_token.as_deref(), Some("at"));
        assert_eq!(tokens.refresh_token.as_deref(), Some("rt"));
        assert_eq!(tokens.expires_in, Some(3600));
        assert_eq!(tokens.scopes(), vec!["user:inference", "user:profile"]);
        let access = access_from(&tokens).unwrap();
        assert_eq!(access.organization.as_deref(), Some("Acme"));
        assert_eq!(plan_label(&access).as_deref(), Some("Acme"));

        assert!(TokenSet::parse(r#"{"refresh_token":"rt"}"#).is_err());
        assert!(TokenSet::parse("not json").is_err());
    }

    #[test]
    fn a_refresh_that_rotated_nothing_keeps_the_token_it_was_given() {
        // The server re-sends `refresh_token` only when it rotated.
        let tokens = TokenSet::parse(r#"{"access_token":"at","expires_in":3600}"#).unwrap();
        assert_eq!(tokens.refresh_token, None);
        assert_eq!(access_from(&tokens).unwrap().organization, None);
    }

    fn authorize_with(key: &str, mint: impl FnOnce(&str) -> Result<TokenSet>) -> Result<Access> {
        CONSOLE_TOKENS.authorize_with(key, REFRESH_ENV_VAR, mint)
    }

    fn cache_test_tokens(rotated: &str) -> TokenSet {
        TokenSet {
            access_token: Some(format!("access-for-{rotated}")),
            refresh_token: Some(rotated.to_string()),
            expires_in: Some(3600),
            ..TokenSet::default()
        }
    }

    #[test]
    fn auth_cache_regression_forget_does_not_wait_for_a_refresh_in_flight() {
        // `forget` runs on the TUI loop when a sign-in lands. A refresh in
        // flight on a backend thread can hold the gate for the whole request
        // timeout, and the loop must never wait behind it — while the
        // refresh that was in flight must not leave its bearer behind under
        // the forgotten key: the next request exchanges afresh.
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let key = "claude-forget-inflight";
        let started = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                authorize_with(key, |_| {
                    started.wait();
                    std::thread::sleep(Duration::from_millis(1500));
                    Ok(cache_test_tokens("claude-forget-inflight-rotated"))
                })
                .unwrap();
            });
            started.wait();
            let asked = Instant::now();
            forget(key);
            assert!(
                asked.elapsed() < Duration::from_millis(700),
                "forget waited on the refresh: {:?}",
                asked.elapsed()
            );
        });
        let exchanges = AtomicUsize::new(0);
        authorize_with(key, |_| {
            exchanges.fetch_add(1, Ordering::SeqCst);
            Ok(cache_test_tokens("claude-forget-inflight-again"))
        })
        .unwrap();
        assert_eq!(
            exchanges.load(Ordering::SeqCst),
            1,
            "the forgotten account exchanges afresh"
        );
        forget(key);
    }

    #[test]
    fn auth_cache_regression_a_rotation_never_overwrites_a_newer_sign_in() {
        // The rotated token is written back only while the store still holds
        // this session's own chain — the token it started with, or what that
        // was last rotated into. A sign-in that landed while the refresh was
        // in flight wrote its own token there, and overwriting it would make
        // the next launch present a retired token: the forced re-login the
        // sign-in had just done.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let stored = |path: &std::path::Path| {
            crate::llm::EnvFile::parse(&std::fs::read_to_string(path).unwrap())
                .get(REFRESH_ENV_VAR)
                .map(str::to_string)
        };
        std::fs::write(&path, format!("{REFRESH_ENV_VAR}=original\nOTHER=keep\n")).unwrap();
        assert!(persist_refresh_to(
            &path,
            REFRESH_ENV_VAR,
            "rotated-1",
            &["original", "original"]
        ));
        assert_eq!(stored(&path).as_deref(), Some("rotated-1"));
        // The next refresh presented the rotated token, and the store holds it.
        assert!(persist_refresh_to(
            &path,
            REFRESH_ENV_VAR,
            "rotated-2",
            &["original", "rotated-1"]
        ));
        assert_eq!(stored(&path).as_deref(), Some("rotated-2"));
        // A sign-in landed meanwhile: the in-flight rotation keeps its hands off.
        std::fs::write(&path, format!("{REFRESH_ENV_VAR}=newer-sign-in\n")).unwrap();
        assert!(!persist_refresh_to(
            &path,
            REFRESH_ENV_VAR,
            "rotated-3",
            &["original", "rotated-2"]
        ));
        assert_eq!(stored(&path).as_deref(), Some("newer-sign-in"));
        // A logout also wins. EnvFile tests cover first writes from an exported token.
        std::fs::write(&path, "OTHER=keep\n").unwrap();
        assert!(!persist_refresh_to(
            &path,
            REFRESH_ENV_VAR,
            "late",
            &["original"]
        ));
    }

    #[test]
    fn auth_cache_regression_concurrent_misses_refresh_once() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let key = "claude-concurrent-original";
        let barrier = Barrier::new(32);
        let exchanges = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let threads: Vec<_> = (0..32)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        authorize_with(key, |presented| {
                            let count = exchanges.fetch_add(1, Ordering::SeqCst);
                            // Keep the first refresh in flight while the other
                            // workers look up the same still-empty cache.
                            std::thread::sleep(Duration::from_millis(25));
                            if count != 0 || presented != key {
                                return Err(LlmError::Decode("refresh token reused".to_string()));
                            }
                            Ok(cache_test_tokens("claude-concurrent-rotated"))
                        })
                    })
                })
                .collect();
            let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
            assert_eq!(exchanges.load(Ordering::SeqCst), 1);
            assert!(results.iter().all(Result::is_ok));
            assert!(results.windows(2).all(|pair| {
                pair[0].as_ref().unwrap().bearer == pair[1].as_ref().unwrap().bearer
            }));
        });
        forget(key);
    }

    #[test]
    fn auth_cache_regression_old_alias_hits_the_newest_bearer_after_expiry() {
        let original = "claude-expiry-original";
        let second = "claude-expiry-second";
        let third = "claude-expiry-third";
        authorize_with(original, |_| Ok(cache_test_tokens(second))).unwrap();
        CONSOLE_TOKENS.state().access.get_mut(second).unwrap().until = Instant::now();
        let refreshed = authorize_with(second, |presented| {
            assert_eq!(presented, second);
            Ok(cache_test_tokens(third))
        })
        .unwrap();
        let from_original = authorize_with(original, |_| {
            panic!("old aliases must hit the freshly minted bearer")
        })
        .unwrap();
        assert_eq!(from_original.bearer, refreshed.bearer);
        assert_eq!(CONSOLE_TOKENS.state().live(original), third);
        forget(original);
        forget(second);
        forget(third);
    }

    #[test]
    fn auth_cache_regression_forget_clears_every_rotation_alias() {
        let original = "claude-forget-original";
        let second = "claude-forget-second";
        let third = "claude-forget-third";
        authorize_with(original, |_| Ok(cache_test_tokens(second))).unwrap();
        CONSOLE_TOKENS.state().access.get_mut(second).unwrap().until = Instant::now();
        authorize_with(second, |_| Ok(cache_test_tokens(third))).unwrap();
        forget(original);
        for key in [original, second, third] {
            assert_eq!(CONSOLE_TOKENS.state().live(key), key);
            assert!(!CONSOLE_TOKENS.state().access.contains_key(key));
        }
    }

    #[test]
    fn logout_keeps_the_chain_an_exported_token_still_presents() {
        // The shell's sign-in stays in effect (docs/providers/logout.md).
        use crate::llm::{AuthScheme, auth};
        let exported = "claude-shell-exported";
        let saved = "claude-shell-saved";
        authorize_with(exported, |_| Ok(cache_test_tokens(saved))).unwrap();
        auth::forget_removed(AuthScheme::AnthropicConsole, saved, Some(exported));
        assert_eq!(CONSOLE_TOKENS.state().live(exported), saved);
        assert!(CONSOLE_TOKENS.state().access.contains_key(saved));
        auth::forget_removed(AuthScheme::AnthropicConsole, saved, None);
        assert_eq!(CONSOLE_TOKENS.state().live(exported), exported);
    }

    #[test]
    fn auth_cache_regression_a_failed_refresh_can_be_retried() {
        let key = "claude-retry-original";
        assert!(
            authorize_with(key, |_| {
                Err(LlmError::Http("temporary failure".to_string()))
            })
            .is_err()
        );
        let fresh = authorize_with(key, |presented| {
            assert_eq!(presented, key);
            Ok(cache_test_tokens("claude-retry-rotated"))
        })
        .unwrap();
        let hit = authorize_with(key, |_| panic!("successful retry must be cached")).unwrap();
        assert_eq!(hit.bearer, fresh.bearer);
        forget(key);
    }

    #[test]
    fn auth_cache_regression_rotations_do_not_retain_obsolete_bearers() {
        let original = "claude-bounded-original";
        for index in 0..64 {
            let current = CONSOLE_TOKENS.state().live(original).to_owned();
            if let Some(entry) = CONSOLE_TOKENS.state().access.get_mut(&current) {
                entry.until = Instant::now();
            }
            authorize_with(original, |_| {
                Ok(cache_test_tokens(&format!("claude-bounded-{index}")))
            })
            .unwrap();
        }
        let entries = CONSOLE_TOKENS
            .state()
            .access
            .keys()
            .filter(|key| key.starts_with("claude-bounded-"))
            .count();
        assert_eq!(entries, 1);
        forget(original);
    }

    #[test]
    fn auth_cache_regression_rotation_from_a_reloaded_config_updates_old_configs() {
        let original = "claude-reloaded-original";
        let second = "claude-reloaded-second";
        let third = "claude-reloaded-third";
        CONSOLE_TOKENS
            .state()
            .note_rotation(original, original, second);
        CONSOLE_TOKENS.state().note_rotation(second, second, third);
        assert_eq!(CONSOLE_TOKENS.state().live(original), third);
        forget(original);
        forget(second);
    }

    #[test]
    fn auth_cache_regression_short_lived_tokens_are_never_cached_past_expiry() {
        assert_eq!(cache_lifetime(Some(0)), Duration::ZERO);
        assert!(cache_lifetime(Some(10)) < Duration::from_secs(10));
    }

    #[test]
    fn the_cache_lifetime_gives_back_the_skew_without_extending_expiry() {
        assert_eq!(
            cache_lifetime(Some(3600)),
            Duration::from_secs(3600 - 300),
            "an hour, minus the five-minute skew"
        );
        // A very short life still caches briefly, always before expiry.
        assert_eq!(cache_lifetime(Some(60)), Duration::from_secs(30));
        assert_eq!(cache_lifetime(Some(0)), Duration::ZERO);
        // A token that doesn't say gets a conservative single minute.
        assert_eq!(cache_lifetime(None), MIN_CACHE);
    }

    #[test]
    fn auth_advice_names_the_thing_to_do_about_each_refusal() {
        // The policy block is not an expiry: signing in again cannot fix it,
        // so the advice has to name the other door.
        let blocked = auth_advice(
            401,
            r#"{"error":{"message":"OAuth authentication is currently not supported."}}"#,
        )
        .expect("advice");
        assert!(blocked.contains("API key"), "{blocked}");
        assert!(
            blocked.contains(crate::app::LoginMethod::ApiKey.label()),
            "the /login row it names exists: {blocked}"
        );

        let expired =
            auth_advice(401, r#"{"error":{"type":"authentication_error"}}"#).expect("advice");
        assert!(expired.contains("/login"), "{expired}");

        // A scope problem, not an expiry — "sign in again" would be wrong.
        let forbidden =
            auth_advice(403, r#"{"error":{"type":"permission_error"}}"#).expect("advice");
        assert!(!forbidden.contains("sign in again"), "{forbidden}");

        let capped = auth_advice(
            429,
            r#"{"error":{"type":"rate_limit_error","details":{"error_code":"enforced_spend_limit_reached"}}}"#,
        )
        .expect("advice");
        assert!(capped.contains("spend limit"), "{capped}");

        let limited = auth_advice(429, r#"{"error":{"type":"rate_limit_error"}}"#).expect("advice");
        assert!(limited.contains("rate-limiting"), "{limited}");

        // An ordinary 400 has nothing useful to add — pass it through.
        assert_eq!(auth_advice(400, r#"{"error":"bad_request"}"#), None);
    }

    #[test]
    fn the_env_var_matches_the_shipped_provider_file() {
        // The rotation write-back cannot ask the provider file, so the two
        // must be pinned to each other.
        let file = super::super::ProvidersFile::builtin();
        let provider = file.get("anthropic_console").expect("shipped");
        assert_eq!(provider.key_env("anthropic_console"), REFRESH_ENV_VAR);
    }

    #[test]
    fn a_loopback_sign_in_names_its_own_port() {
        let signin = begin_signin().expect("a port, or the hosted fallback");
        if signin.is_loopback() {
            assert!(
                signin.redirect_uri.starts_with("http://localhost:"),
                "{}",
                signin.redirect_uri
            );
            assert!(signin.redirect_uri.ends_with("/callback"));
        } else {
            assert_eq!(signin.redirect_uri, HOSTED_REDIRECT_URI);
        }
        assert!(signin.url.contains("code_challenge="));
    }
}
