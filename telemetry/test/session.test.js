// The website's sign-in (docs/distribution/announcements.md *Signing in*): a
// cookie that proves the token was typed, without holding it.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import {
  SESSION_DAYS,
  clearedCookie,
  createSession,
  cspFor,
  isSameOrigin,
  sameSecret,
  safeReturnPath,
  sessionCookie,
  verifySession,
} from '../src/session.js';

const TOKEN = 'correct horse battery staple';
const NOW = Date.UTC(2027, 0, 2, 12);
const DAY = 24 * 60 * 60 * 1000;

test('a session is good for its days, under the token that made it', async () => {
  const session = await createSession(TOKEN, NOW);
  const cookie = `theme=x; az_session=${session}; other=1`;
  assert.equal(await verifySession(TOKEN, cookie, NOW), true);
  assert.equal(await verifySession(TOKEN, cookie, NOW + SESSION_DAYS * DAY - 1), true);
  assert.equal(await verifySession(TOKEN, cookie, NOW + SESSION_DAYS * DAY + 1), false, 'expired');
  assert.equal(await verifySession('a new token', cookie, NOW), false, 'changing the token signs everyone out');
  assert.doesNotMatch(session, /correct|horse|staple/, 'the cookie never holds the token');
});

test('a forged, edited or missing session is refused without an error', async () => {
  const session = await createSession(TOKEN, NOW);
  const [expires, mac] = session.split('.');
  for (const value of [
    '', 'x', '.', `${expires}.`, `.${mac}`, `${Number(expires) + DAY}.${mac}`, `${expires}.${mac.slice(1)}`,
    `${expires}.${'0'.repeat(64)}`, `${expires}.${mac}.x`, `1e99.${mac}`, `${expires}.${mac.toUpperCase()}`,
  ]) {
    assert.equal(await verifySession(TOKEN, `az_session=${value}`, NOW), false, value);
  }
  for (const header of [null, undefined, '', 'az_session', `xaz_session=${session}`]) {
    assert.equal(await verifySession(TOKEN, header, NOW), false, String(header));
  }
  assert.equal(await verifySession('', `az_session=${session}`, NOW), false, 'no token configured, nobody is signed in');
  assert.equal(await verifySession(undefined, `az_session=${session}`, NOW), false);
});

test('the cookie is out of reach of scripts, other sites and plain http', () => {
  assert.equal(sessionCookie('v', { secure: true }),
    `az_session=v; Path=/; Max-Age=${SESSION_DAYS * 86400}; HttpOnly; SameSite=Lax; Secure`);
  assert.doesNotMatch(sessionCookie('v', { secure: false }), /Secure/, 'a local worker is plain http');
  assert.match(clearedCookie({ secure: true }), /^az_session=; Path=\/; Max-Age=0; HttpOnly/);
});

test('secrets are compared whole', async () => {
  assert.equal(await sameSecret(TOKEN, TOKEN), true);
  for (const [a, b] of [[TOKEN, `${TOKEN} `], [TOKEN, TOKEN.slice(1)], ['', TOKEN], [TOKEN, ''], ['', ''], [TOKEN, null], [undefined, undefined]]) {
    assert.equal(await sameSecret(a, b), false, JSON.stringify([a, b]));
  }
});

test('a change has to come from this site', () => {
  const post = (headers) => new Request('https://c.example/announcements', { method: 'POST', headers });
  assert.equal(isSameOrigin(post({ origin: 'https://c.example' })), true);
  for (const headers of [{}, { origin: 'null' }, { origin: 'https://evil.example' }, { origin: 'http://c.example' }, { origin: 'https://c.example.evil.example' }]) {
    assert.equal(isSameOrigin(post(headers)), false, JSON.stringify(headers));
  }
});

test('signing in returns to the page that asked, and only on this site', () => {
  assert.equal(safeReturnPath('/announcements/k3v9q2m7x1pd?country=PH'), '/announcements/k3v9q2m7x1pd?country=PH');
  assert.equal(safeReturnPath('/'), '/');
  assert.equal(safeReturnPath('/?days=7'), '/?days=7');
  for (const path of [null, '', 'announcements', '//evil.example', '/\\evil.example', 'https://evil.example', '/\t/evil.example', '/signin', '/signin?next=/signin', '/signout']) {
    assert.equal(safeReturnPath(path), '/announcements', String(path));
  }
});

test('the page may run its own scripts and nothing else', () => {
  const csp = cspFor('n0nce');
  for (const rule of ["default-src 'none'", "script-src 'nonce-n0nce'", "font-src 'self'", "form-action 'self'", "frame-ancestors 'none'", "base-uri 'none'"]) {
    assert.ok(csp.split('; ').includes(rule), rule);
  }
  assert.doesNotMatch(csp, /script-src[^;]*unsafe|https?:/);
});
