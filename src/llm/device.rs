//! The RFC 8628 device grant shared by xAI and Meta Muse. Each provider
//! supplies its own endpoints and decides what to store after approval.
//! See `docs/providers/xai.md` and `docs/providers/meta.md`.

use std::io::Read;
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::mcp::form_encode;
use super::{ClientKind, LlmError, Result};
use crate::stream::CancelToken;

/// RFC 8628's device-code grant type.
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// The code's life when the answer names none — fifteen minutes, the life a
/// device code commonly has — and RFC 8628's own default poll interval.
const DEFAULT_EXPIRES: u64 = 900;
const DEFAULT_INTERVAL: u64 = 5;

/// What a `slow_down` that names no interval of its own adds to the current
/// one: RFC 8628 §3.5's five seconds. One that names an interval is taken at
/// its word instead (pi's fix for a clock that drifts in a VM).
const SLOW_DOWN_STEP: u64 = 5;

/// The slowest the poll ever gets. An answer naming an interval of an hour —
/// at the start or in a `slow_down` — would otherwise leave the page counting
/// down long after the user approved, or past the code's own life.
pub const MAX_INTERVAL: Duration = Duration::from_secs(60);

/// Per-operation deadline for the flow's requests — a small round trip each,
/// with a user watching.
pub(super) const OP_TIMEOUT: Duration = Duration::from_secs(30);

/// The most any of the flow's responses may buffer — the other sign-ins'
/// bound. It also bounds what a *failure* can put on the page: an
/// intercepting proxy answers a blocked request with an HTML page, and that
/// page would otherwise become the "reason" the user reads.
const BODY_MAX_BYTES: u64 = 64 * 1024;

/// One nap between cancel checks while the poll waits.
const POLL_NAP: Duration = Duration::from_millis(200);

/// One poll's body: the device-code grant, the client and the code, per
/// RFC 8628.
#[must_use]
pub(super) fn poll_body(client_id: &str, device_code: &str) -> String {
    form_encode(&[
        (String::from("grant_type"), DEVICE_GRANT.to_string()),
        (String::from("client_id"), client_id.to_string()),
        (String::from("device_code"), device_code.to_string()),
    ])
}

// ---------------------------------------------------------------------------
// The device flow's wire shapes (pure)
// ---------------------------------------------------------------------------

/// What the device-code request answered: the code the poll presents, and
/// the short code the user approves in a browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCode {
    /// The server's handle on this attempt — presented by every poll, never
    /// shown.
    pub(super) device_code: String,
    /// The short code the user approves.
    user_code: String,
    /// The page to approve it at.
    verification_uri: String,
    /// The same page with the code filled in — what the page links when the
    /// answer names it, so one click is the whole step.
    verification_uri_complete: Option<String>,
    /// How long the code stays valid, in seconds.
    expires_in: u64,
    /// The minimum seconds between polls, as sent.
    interval: u64,
}

impl DeviceCode {
    /// Parse the code response.
    ///
    /// # Errors
    /// A body that isn't the response's shape, names no code or no page to
    /// approve it at, or names a page that is not a trusted link
    /// ([`is_trusted_link`]) is a decode error — there is nothing to show
    /// or poll with either way.
    pub fn parse(body: &str) -> Result<Self> {
        let raw: RawDeviceCode =
            serde_json::from_str(body).map_err(|e| LlmError::Decode(e.to_string()))?;
        if raw.device_code.is_empty() || raw.user_code.is_empty() || raw.verification_uri.is_empty()
        {
            return Err(LlmError::Decode(
                "the server returned no device code".to_string(),
            ));
        }
        let complete = raw
            .verification_uri_complete
            .filter(|link| !link.trim().is_empty());
        // Both links are checked, the plain one too: an answer naming a link
        // that is no web page is not one to show any part of.
        for link in std::iter::once(&raw.verification_uri).chain(complete.as_ref()) {
            if !is_trusted_link(link) {
                return Err(LlmError::Decode(format!(
                    "the device code named a page that is not a secure web link: {link}"
                )));
            }
        }
        // A zero is no pacing at all — RFC 8628 allows an interval of 0,
        // which here would be a tight loop — so it reads as the default.
        let seconds = |raw: Option<RawSeconds>, default: u64| {
            raw.and_then(|s| s.seconds())
                .filter(|&s| s > 0)
                .unwrap_or(default)
        };
        Ok(Self {
            device_code: raw.device_code,
            user_code: raw.user_code,
            verification_uri: raw.verification_uri,
            verification_uri_complete: complete,
            expires_in: seconds(raw.expires_in, DEFAULT_EXPIRES),
            interval: seconds(raw.interval, DEFAULT_INTERVAL),
        })
    }

    /// The link the page shows: the prefilled page when the answer named
    /// one, else the plain one.
    #[must_use]
    pub fn verification_link(&self) -> &str {
        self.verification_uri_complete
            .as_deref()
            .unwrap_or(&self.verification_uri)
    }

    /// The code to show and copy.
    #[must_use]
    pub fn user_code(&self) -> &str {
        &self.user_code
    }

    /// How long the code stays valid — what the page counts down from and
    /// what the poll's deadline is.
    #[must_use]
    pub fn lifetime(&self) -> Duration {
        Duration::from_secs(self.expires_in.max(1))
    }

    /// How long to wait between polls: what the server asked, held between a
    /// second (a zero would be a tight loop) and [`MAX_INTERVAL`].
    #[must_use]
    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.interval).clamp(Duration::from_secs(1), MAX_INTERVAL)
    }
}

/// Is `link` one to put on the page for the user to click — `https`, or
/// `http` to this machine's loopback (the smoke suite's stub)? Anything else
/// in a device-code answer is refused rather than shown: the page is a link,
/// and pi's same check exists so a hostile answer cannot hand the user
/// something other than a web page.
#[must_use]
pub fn is_trusted_link(link: &str) -> bool {
    let Ok(url) = url::Url::parse(link.trim()) else {
        return false;
    };
    match url.scheme() {
        "https" => url.host().is_some(),
        "http" => match url.host() {
            Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        },
        _ => false,
    }
}

/// The wire shape of the code response. `expires_in` and `interval` are read
/// as a number or a string holding one — the tolerance `docs/providers/chatgpt.md`'s
/// device code extends.
#[derive(Debug, Deserialize)]
struct RawDeviceCode {
    #[serde(default)]
    device_code: String,
    #[serde(default)]
    user_code: String,
    #[serde(default)]
    verification_uri: String,
    #[serde(default)]
    verification_uri_complete: Option<String>,
    #[serde(default)]
    expires_in: Option<RawSeconds>,
    #[serde(default)]
    interval: Option<RawSeconds>,
}

/// A count of seconds as an answer spells it: a whole number, a fractional
/// one, or a string holding either.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawSeconds {
    Whole(u64),
    Fraction(f64),
    Text(String),
}

impl RawSeconds {
    /// The whole seconds, rounded down; `None` for a negative, non-finite or
    /// unparseable value.
    fn seconds(&self) -> Option<u64> {
        // Rounded down; a float-to-integer cast saturates rather than wraps.
        let from_float = |f: f64| (f.is_finite() && f >= 0.0).then(|| f.floor() as u64);
        match self {
            Self::Whole(n) => Some(*n),
            Self::Fraction(f) => from_float(*f),
            Self::Text(text) => {
                let text = text.trim();
                text.parse::<u64>()
                    .ok()
                    .or_else(|| text.parse::<f64>().ok().and_then(from_float))
            }
        }
    }
}

/// What one poll of the token endpoint established. Pending and slow-down
/// arrive as an OAuth **error in the body** of a 4xx, so the verdict reads
/// the JSON even on failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// The user approved the code: the token set it minted.
    Approved(TokenSet),
    /// Not approved yet — ask again after the interval.
    Pending,
    /// The server asked for a slower cadence — at the interval it named,
    /// when it named one.
    SlowDown(Option<u64>),
    /// A failure on the way there rather than an answer — a proxy's error
    /// page, a rate limit, a timeout, a server briefly down. The code is
    /// still good: ask again after the interval.
    Retry,
    /// The flow is over — the sentence to show.
    Denied(String),
}

/// Read one poll's answer. An access token is an approval, the RFC 8628
/// errors are a wait, a slower wait or the end of the flow, a status saying
/// the trip failed (408, 429, a 5xx) with no such error in its body is one
/// more wait, and any other answer ends the flow naming its status.
#[must_use]
pub(super) fn poll_verdict(
    provider: &str,
    status: u16,
    body: &str,
    accept_error_token: bool,
) -> Poll {
    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    struct Raw {
        error: Option<String>,
        error_description: Option<String>,
        interval: Option<RawSeconds>,
    }
    if (accept_error_token || (200..300).contains(&status))
        && let Ok(tokens) = TokenSet::parse(body)
    {
        return Poll::Approved(tokens);
    }
    // A timeout, a rate limit, a server or a proxy in front of it failing:
    // none of those says anything about the code, which is still good, so the
    // next poll may well succeed — unless the body is an answer this flow
    // knows, which keeps its meaning whatever status carried it.
    let transient = status == 408 || status == 429 || status >= 500;
    let Ok(raw) = serde_json::from_str::<Raw>(body) else {
        if transient {
            return Poll::Retry;
        }
        return Poll::Denied(format!(
            "{provider} answered {status} to the device code poll"
        ));
    };
    // A denial carries the server's own sentence when it wrote one; the fixed
    // line is the fallback, because a bare code is not something a user can
    // act on.
    let denial = |fallback: &str| {
        raw.error_description
            .clone()
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    match raw.error.as_deref() {
        Some("authorization_pending") => Poll::Pending,
        Some("slow_down") => Poll::SlowDown(
            raw.interval
                .as_ref()
                .and_then(RawSeconds::seconds)
                .filter(|&secs| secs > 0),
        ),
        Some("access_denied" | "authorization_denied") => Poll::Denied(denial(
            "the sign-in was denied in the browser — press Esc and try again",
        )),
        Some("expired_token") => Poll::Denied(denial(
            "the device code expired — press Esc and sign in again",
        )),
        Some("invalid_grant") => Poll::Denied(denial(
            "the device code is no longer valid — press Esc and sign in again",
        )),
        _ if transient => Poll::Retry,
        Some(other) => Poll::Denied(format!(
            "{provider} refused the sign-in: {other} — press Esc and try again"
        )),
        None => Poll::Denied(format!(
            "{provider} answered {status} to the device code poll"
        )),
    }
}

/// What the token endpoint answers, for the device-code grant and the
/// refresh grant alike.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenSet {
    /// The access token. Meta exchanges this for a Model API key.
    pub access_token: String,
    /// The refresh token. Required by xAI at sign-in. A refresh may leave
    /// it out, meaning "keep the one you have".
    pub refresh_token: Option<String>,
    /// The access token's life, in seconds.
    pub expires_in: Option<u64>,
    /// The OpenID identity token, whose `email` claim names the account. The
    /// sign-in's answer carries one; a refresh's does not.
    pub id_token: Option<String>,
}

impl TokenSet {
    /// Parse a token response.
    ///
    /// # Errors
    /// A body that isn't an object, or that carries no access token, is a
    /// decode error — there is nothing to authenticate with either way.
    pub fn parse(body: &str) -> Result<Self> {
        #[derive(Debug, Default, Deserialize)]
        #[serde(default)]
        struct Raw {
            access_token: Option<String>,
            refresh_token: Option<String>,
            expires_in: Option<RawSeconds>,
            id_token: Option<String>,
        }
        let raw: Raw = serde_json::from_str(body).map_err(|e| LlmError::Decode(e.to_string()))?;
        let access_token = raw
            .access_token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .ok_or_else(|| LlmError::Decode("the server returned no access token".to_string()))?;
        let text = |value: Option<String>| {
            value
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
        };
        Ok(Self {
            access_token,
            refresh_token: text(raw.refresh_token),
            expires_in: raw.expires_in.as_ref().and_then(RawSeconds::seconds),
            id_token: text(raw.id_token),
        })
    }
}

/// Read a response body, bounded.
pub(super) fn read_body(resp: reqwest::blocking::Response) -> String {
    let mut body = String::new();
    let _ = resp.take(BODY_MAX_BYTES).read_to_string(&mut body);
    body
}

/// POST a form to `url`, returning the status and the bounded body.
pub(super) fn post_form(kind: ClientKind, url: &str, body: String) -> Result<(u16, String)> {
    let client = super::cached_client(OP_TIMEOUT, kind)?;
    let resp = client
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(body)
        .send()
        .map_err(|e| LlmError::transport(&e))?;
    let status = resp.status().as_u16();
    Ok((status, read_body(resp)))
}

/// Sleep `total` in [`POLL_NAP`] slices, returning `false` the moment
/// `cancel` trips — [`super::chatgpt`]'s nap, for the same reason.
fn nap(total: Duration, cancel: &CancelToken) -> bool {
    let until = Instant::now() + total;
    while Instant::now() < until {
        if cancel.is_cancelled() {
            return false;
        }
        std::thread::sleep(POLL_NAP.min(until.saturating_duration_since(Instant::now())));
    }
    !cancel.is_cancelled()
}

/// The interval after a `slow_down`: the one the server named, else RFC 8628
/// §3.5's five seconds more — never faster than the current one, since the
/// server has just said it was too fast, and never slower than
/// [`MAX_INTERVAL`].
#[must_use]
pub fn slowed(interval: Duration, named: Option<u64>) -> Duration {
    named
        .map_or(
            interval + Duration::from_secs(SLOW_DOWN_STEP),
            Duration::from_secs,
        )
        .max(interval)
        .min(MAX_INTERVAL)
}

/// Wait before the first poll. Cap each wait at the code's remaining life
/// and check cancellation throughout, including after a slow response.
pub(super) fn await_token(
    kind: ClientKind,
    device: &DeviceCode,
    cancel: &CancelToken,
    client_id: &str,
    url: &str,
    poll_verdict: fn(u16, &str) -> Poll,
) -> Result<TokenSet> {
    let start = Instant::now();
    let mut interval = device.poll_interval();
    let body = poll_body(client_id, &device.device_code);
    loop {
        let wait = interval.min(device.lifetime().saturating_sub(start.elapsed()));
        if !nap(wait, cancel) {
            return Err(LlmError::Cancelled);
        }
        if start.elapsed() >= device.lifetime() {
            return Err(LlmError::Decode(
                "the device code expired — press Esc and sign in again".to_string(),
            ));
        }
        let (status, text) = post_form(kind, url, body.clone())?;
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        match poll_verdict(status, &text) {
            Poll::Approved(tokens) => return Ok(tokens),
            Poll::Pending | Poll::Retry => {}
            Poll::SlowDown(named) => interval = slowed(interval, named),
            Poll::Denied(reason) => {
                return Err(LlmError::Api {
                    status,
                    body: reason,
                });
            }
        }
    }
}
