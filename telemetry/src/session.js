// Signing in to the website's own pages (docs/distribution/announcements.md
// *Signing in*). There is no session table: the cookie holds an expiry and an
// HMAC of it keyed on DASHBOARD_TOKEN, so a new token signs every browser out
// and a stolen database holds nothing to sign in with.

/** How long a browser stays signed in. */
export const SESSION_DAYS = 30;
const COOKIE = 'az_session';
const SESSION_MS = SESSION_DAYS * 24 * 60 * 60 * 1000;
const SCOPE = 'alter-zero:session:v1';
const HOME = '/announcements';
const encoder = new TextEncoder();

async function hmac(secret, message) {
  const key = await crypto.subtle.importKey('raw', encoder.encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return new Uint8Array(await crypto.subtle.sign('HMAC', key, encoder.encode(message)));
}

const hex = (bytes) => [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('');

/**
 * Whether two secrets are the same, in time that doesn't say how much of them
 * is. Both are digested first, which also hides their length. Nothing equals
 * an empty or missing one.
 */
export async function sameSecret(a, b) {
  if (typeof a !== 'string' || typeof b !== 'string' || !a || !b) return false;
  const [left, right] = await Promise.all([a, b].map((value) => hmac(SCOPE, value)));
  let different = 0;
  for (let i = 0; i < left.length; i += 1) different |= left[i] ^ right[i];
  return different === 0;
}

const proof = async (token, expires) => hex(await hmac(token, `${SCOPE}:${expires}`));

/** The cookie's value for a browser that has just shown the token. */
export async function createSession(token, now = Date.now()) {
  const expires = now + SESSION_MS;
  return `${expires}.${await proof(token, expires)}`;
}

/** Whether a `Cookie` header carries a session this token made, still in time. */
export async function verifySession(token, cookieHeader, now = Date.now()) {
  if (!token || typeof cookieHeader !== 'string') return false;
  const pair = cookieHeader.split(';').map((part) => part.trim()).find((part) => part.startsWith(`${COOKIE}=`));
  const match = /^(\d{13,16})\.([0-9a-f]{64})$/.exec(pair?.slice(COOKIE.length + 1) ?? '');
  if (!match || Number(match[1]) < now) return false;
  return sameSecret(match[2], await proof(token, match[1]));
}

const attributes = (age, secure) => `Path=/; Max-Age=${age}; HttpOnly; SameSite=Lax${secure ? '; Secure' : ''}`;

export function sessionCookie(value, { secure }) {
  return `${COOKIE}=${value}; ${attributes(SESSION_DAYS * 86400, secure)}`;
}

export function clearedCookie({ secure }) {
  return `${COOKIE}=; ${attributes(0, secure)}`;
}

/** A change is taken only from a form on this very site. */
export function isSameOrigin(request) {
  return request.headers.get('origin') === new URL(request.url).origin;
}

/** Where to go once signed in: a path on this site, or the announcements. */
export function safeReturnPath(raw) {
  if (typeof raw !== 'string' || !/^\/(?:[^/\\\s][^\\\s]*)?$/.test(raw) || /^\/sign(in|out)\b/.test(raw)) return HOME;
  return raw;
}

/**
 * The pages' content policy. They print words strangers typed, on a screen
 * that can publish to everyone, so even a mistake in the escaping must not
 * run: only the two scripts carrying this response's nonce do.
 */
export function cspFor(nonce) {
  return [
    "default-src 'none'",
    `script-src 'nonce-${nonce}'`,
    "style-src 'unsafe-inline'",
    "font-src 'self'",
    "img-src 'self' data:",
    "form-action 'self'",
    "frame-ancestors 'none'",
    "base-uri 'none'",
  ].join('; ');
}
