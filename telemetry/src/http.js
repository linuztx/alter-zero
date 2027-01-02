// The shapes every response here takes (docs/distribution/telemetry.md
// *Routes*). This worker is a private counter with a maintainer's pages on
// it: nothing it serves should be indexed or held in a cache, so that rule is
// written once, here, rather than on the responses that happen to print
// numbers.
import { normalizeCountry } from './lib.js';
import { RATE_LIMIT_RETRY_SECONDS } from './rate-limit.js';
import { readBoundedText } from './request-body.js';
import { cspFor } from './session.js';

export const NO_STORE = { 'cache-control': 'no-store', 'x-robots-tag': 'noindex' };
const HTML = 'text/html; charset=utf-8';
const TEXT = 'text/plain; charset=utf-8';
const JSON_TYPE = 'application/json; charset=utf-8';

/** A plain-text response. */
export function plain(status, message, headers) {
  return new Response(`${message}\n`, { status, headers: { 'content-type': TEXT, ...NO_STORE, ...headers } });
}

/** A value as JSON, already serialized or not. */
export function json(status, value, headers) {
  const body = typeof value === 'string' ? value : JSON.stringify(value);
  return new Response(body, { status, headers: { 'content-type': JSON_TYPE, ...NO_STORE, ...headers } });
}

/** A JSON `{ error }`: what every route a program calls refuses with. */
export function refuse(status, error, headers) {
  return json(status, { error }, headers);
}

/**
 * A page for the browser. `render` is handed the nonce the response's policy
 * names, since a script without it doesn't run.
 */
export function page(status, render, headers) {
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(18))));
  return new Response(render(nonce), {
    status,
    headers: {
      'content-type': HTML,
      'content-security-policy': cspFor(nonce),
      'referrer-policy': 'same-origin',
      'x-content-type-options': 'nosniff',
      ...NO_STORE,
      ...headers,
    },
  });
}

/** Go and read `location`: what a form that was taken answers. */
export function seeOther(location, headers) {
  return new Response(null, { status: 303, headers: { location, ...NO_STORE, ...headers } });
}

/** Done, and nothing to say about it. */
export function noContent() {
  return new Response(null, { status: 204, headers: NO_STORE });
}

/** What a rate-limit verdict other than `allowed` answers. */
export function refuseLimited(verdict, what) {
  const headers = { 'retry-after': String(RATE_LIMIT_RETRY_SECONDS) };
  return verdict === 'limited'
    ? refuse(429, `too many ${what}`, headers)
    : refuse(503, 'telemetry temporarily unavailable', headers);
}

/** Read a body of at most `maxBytes`: `{ text }`, or `{ refusal }` as `deny` words it. */
async function readText(request, maxBytes, deny) {
  const tooLarge = () => ({ refusal: deny(413, `body must be at most ${maxBytes} bytes`) });
  const declared = Number.parseInt(request.headers.get('content-length') ?? '0', 10);
  if (declared > maxBytes) return tooLarge();
  const read = await readBoundedText(request, maxBytes);
  if (read.ok) return read;
  return read.reason === 'too-large' ? tooLarge() : { refusal: deny(400, 'body could not be read') };
}

/** Read a JSON body of at most `maxBytes`: `{ body }`, or `{ refusal }`. */
export async function readJson(request, maxBytes) {
  const { text, refusal } = await readText(request, maxBytes, refuse);
  if (refusal) return { refusal };
  try {
    return { body: JSON.parse(text) };
  } catch {
    return { refusal: refuse(400, 'body is not JSON') };
  }
}

/** Read a form of at most `maxBytes`: `{ form }`, or `{ refusal }`. */
export async function readForm(request, maxBytes) {
  const { text, refusal } = await readText(request, maxBytes, plain);
  return refusal ? { refusal } : { form: new URLSearchParams(text) };
}

/**
 * The country the edge saw, never the address: `request.cf` is Cloudflare's
 * own lookup on the peer; the header is the same fact for a request that
 * arrived through a custom-domain proxy.
 */
export function edgeCountry(request) {
  return normalizeCountry(request.cf?.country ?? request.headers.get('cf-ipcountry'));
}
