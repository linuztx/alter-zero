import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { surrounds } from '../testkit/crest.js';
import { manners, stand } from '../public/js/dungeon/mimic.js';

test('it chews on the page until somebody looks, and then it is a chest', () => {
  const day = Array.from({ length: 200 }, (_, i) => manners(i * 40));
  assert.ok(day.some(({ open }) => open) && day.some(({ open }) => !open));
  assert.ok(day.some(({ burps }) => burps));
  // No more than three snaps in a second
  let snaps = 0;
  for (let i = 1; i <= 25; i += 1) snaps += Number(day[i].open !== day[i - 1].open);
  assert.ok(snaps > 1 && snaps <= 6, `${snaps} in a second`);
  for (const t of [0, 300, 900, 2100]) {
    assert.deepEqual(manners(t, 0), { open: false, chews: false, burps: false, peeks: false });
    assert.equal(manners(t, 700).peeks, true, 'it looks whether they are gone');
    assert.equal(manners(t, 700).open, false);
  }
  assert.deepEqual(manners(4000, Infinity, true), { open: true, chews: false, burps: false, peeks: false });
});

test('he and the chest both fit, on any window', () => {
  for (const width of [320, 360, 390, 430, 760, 1440, 2560]) {
    const s = width < 760 ? 3 : 4;
    const W = Math.ceil(width / s);
    const { him, chest } = stand(W);
    assert.ok(him - 19 >= 0 && chest + 32 <= W, `${width}: ${him}, ${chest} of ${W}`);
    // His torch may be in front of it, but he isn't
    assert.ok(chest - 31 > him + 18, `he stands in the chest at ${width}`);
  }
});

test('the page that is missing says so, draws itself, and rests when asked to', async () => {
  for (const [width, height] of [[1440, 900], [390, 844]]) {
    const page = browser('404.html', { width, height, layout: () => [0, 0, width, height] });
    await import(`../public/js/lost.js?width=${width}`);
    await page.advance(3000);
    assert.deepEqual(page.errors, []);
    for (const canvas of page.findAll('canvas')) assert.ok(page.drawn(canvas) > 0);
    assert.match(page.find('h1').textContent, /mimic/);
    assert.equal(page.find('a').getAttribute('href'), '/');
    assert.ok(surrounds(page.sheet(page.find('.dots'))) > 0.85, 'he is lost in the dark');
    page.setCalm(true);
    await page.advance(300);
    assert.ok(page.idle);
  }
});
