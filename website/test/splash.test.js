// He comes home (public/js/moon/splash.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { browser } from '../testkit/browser.js';
import { BLUES, surrounds } from '../testkit/crest.js';
import { WIDTHS, dotOf, marginOf } from '../testkit/widths.js';
import { INK, codeWide } from '../public/js/paints.js';
import { Page } from '../public/js/page.js';
import { Stage } from '../public/js/stage.js';
import { Mission } from '../public/js/moon/mission.js';
import { Splash } from '../public/js/moon/splash.js';

const SECTION = `<html><body><div class="moon"><section id="splash">
<div class="scene ground"><canvas class="dots"></canvas></div>
<div class="scene water"><canvas class="dots"></canvas><canvas class="type"></canvas><canvas class="type"></canvas><canvas class="type"></canvas></div>
<h2>Splashdown</h2><p class="intro">He is free</p><div class="panel"></div><div class="drop"></div>
<div class="seagrid"><canvas class="patch"></canvas>
<div class="tally"><dl>${['prints', 'problems', 'rooms', 'homes', 'socks'].map((run) => `<div><dd data-run="${run}"></dd></div>`).join('')}</dl><p><b data-rank></b> <span data-why></span></p></div>
<div class="leave"></div></div>
</section></div></body></html>`;

/** Where everything is in a window of this width, about as the style sheet has it, with the section's top at 0. */
function laid(width) {
  const edge = marginOf(width);
  const across = width - edge * 2;
  const phone = width < 760;
  const beside = width > 1240;
  // The words take more lines on a phone, and so does the command
  const narrow = width < 500;
  const intro = [edge, phone ? 131 : 145, Math.min(560, across), narrow ? 90 : 60];
  const under = intro[1] + intro[3] + 22;
  const panel = [phone ? edge - 8 : edge, under, Math.min(612, across + (phone ? 16 : 0)), narrow ? 296 : 181];
  const drop = beside ? [edge + 640, 80, across - 640, 330] : [edge, under + panel[3], across, phone ? 400 : 470];
  const sea = drop[1] + drop[3] + (phone ? 96 : 158);
  const next = phone ? 260 : 0;
  return {
    h2: [edge, 80, narrow ? 220 : 420, narrow ? 37 : 60],
    intro,
    panel,
    drop,
    seagrid: [edge, sea, across, phone ? 960 : 270],
    patch: [phone ? width / 2 - 116 : edge, sea, 232, 232],
    tally: [phone ? edge : edge + 276, sea + next, phone ? across : (across - 276) / 2, 260],
    leave: [phone ? edge : edge + 300 + (across - 276) / 2, sea + next * 2, phone ? across : (across - 276) / 2 - 24, 260],
    whole: [0, 0, width, sea + (phone ? 960 : 270) + (phone ? 64 : 24)],
  };
}

function open({ width = 1440, height = 900, ...options } = {}) {
  const at = laid(width);
  const layout = (element) => {
    for (const name of ['intro', 'panel', 'drop', 'seagrid', 'patch', 'tally', 'leave']) if (element.classList.contains(name)) return at[name];
    return element.tagName === 'H2' ? at.h2 : at.whole;
  };
  const page = browser(SECTION, { width, height, layout, ...options });
  const mission = new Mission();
  const falls = [];
  const splash = new Splash(new Page(page.find('.moon'), new Stage()), page.find('section'), mission, (k) => falls.push(k));
  const [fire, says, note] = page.findAll('.water .type');
  /** Where the letters on a canvas are in the scene, in pixels. It is no bigger than they need, so it has a place of its own. */
  const letters = (canvas) => canvas.context.written.map(({ text, at: [x, y] }) => (
    { text, x: x / devicePixelRatio + parseFloat(canvas.style.left), y: y / devicePixelRatio + parseFloat(canvas.style.top) }));
  return {
    page, mission, splash, falls, at, s: dotOf(width),
    dots: () => page.sheet(page.find('.water .dots')),
    fire: () => page.written(fire).length,
    says: () => page.written(says).join(' '),
    // Every line of it is written twice: its dark edge, and then the letters
    note: () => [...new Set(page.written(note))].join(' '),
    /** The box that takes, in pixels, if it is there. */
    noted: () => {
      if (!page.written(note).length) return undefined;
      const lines = letters(note).map(({ text, x, y }) => ({ x, y, half: codeWide(text, note.context.size) / 2 }));
      const [low, high] = [Math.min, Math.max];
      return {
        left: low(...lines.map(({ x, half }) => x - half)), right: high(...lines.map(({ x, half }) => x + half)),
        top: low(...lines.map(({ y }) => y)) - note.context.size / 2, foot: high(...lines.map(({ y }) => y)) + note.context.size / 2,
      };
    },
    sparks: () => letters(fire),
    run: () => Object.fromEntries(page.findAll('[data-run]').map((dd) => [dd.dataset.run, dd.textContent])),
    rank: () => [page.find('[data-rank]').textContent, page.find('[data-why]').textContent],
  };
}

/** Whether he has his arms up: then his highest row is as wide as he is, and not only his crown. */
function cheers({ data, width }) {
  const dots = new Uint32Array(data.buffer);
  const row = dots.findIndex((c) => BLUES.has(c));
  const line = [...dots.subarray(row - (row % width), row - (row % width) + width)];
  return line.findLastIndex((c) => BLUES.has(c)) - line.findIndex((c) => BLUES.has(c)) > 30;
}

test('he falls as the page is read, and never faster than he can', async () => {
  const at = open();
  at.page.scrollTo(-700);
  await at.page.advance(1500);
  assert.equal(at.splash.fell, 0, 'only the top of it is in sight');
  assert.equal(at.fire(), 0);
  // Straight to the end of the page: he takes his time
  at.page.scrollTo(at.at.whole[3] - 900);
  await at.page.advance(600);
  assert.ok(at.splash.fell > 0.1 && at.splash.fell < 0.4, `${at.splash.fell}`);
  assert.ok(at.fire() > 30, 'and everything turns into letters');
  await at.page.advance(700);
  assert.ok(at.splash.fell > 0.4 && at.splash.fell < 0.8);
  assert.equal(at.fire(), 0, 'until his parachutes open');
  assert.equal(at.says(), '');
  await at.page.advance(1700);
  assert.equal(at.splash.fell, 1);
  assert.equal(at.falls.at(-1), 1);
  at.falls.slice(1).forEach((k, i) => assert.ok(k > at.falls[i]));
  // He gets out and has a look round
  await at.page.advance(2300);
  assert.equal(at.says(), 'It smells of duck.');
  await at.page.advance(3500);
  assert.equal(at.says(), '');
  const told = at.falls.length;
  await at.page.advance(1000);
  assert.equal(at.falls.length, told, 'and then he is home');
  assert.deepEqual(at.page.errors, []);
});

test('somebody who scrolls back sends him up again', async () => {
  const at = open();
  at.page.scrollTo(at.at.whole[3] - 900);
  await at.page.advance(4000);
  assert.equal(at.splash.fell, 1);
  at.page.scrollTo(-700);
  await at.page.advance(3000);
  assert.equal(at.splash.fell, 0);
});

test('he and the duck are there first, and then the last crate comes', async () => {
  const at = open();
  const count = (ink) => [...new Uint32Array(at.dots().data.buffer)].filter((c) => c === ink).length;
  at.page.scrollTo(at.at.whole[3] - 900);
  await at.page.advance(3200);
  const boards = count(INK.B);
  await at.page.advance(6500);
  assert.ok(count(INK.B) > boards + 120, `${boards} and then ${count(INK.B)}`);
  assert.ok(surrounds(at.dots()) > 0.85, `${surrounds(at.dots())}`);
});

test('he never passes behind the words, however wide the window is', async () => {
  for (const width of [320, 390, 430, 600, 759, 760, 820, 900, 1000, 1100, 1240, 1241, 1366, 1920]) {
    const at = open({ width, height: 1000 });
    const till = at.at.whole[3] - 1000;
    let burnt = 0;
    for (let i = 0; i < 48; i += 1) {
      at.page.scrollTo(-900 + (till + 900) * Math.min(1, i / 36));
      await at.page.advance(100);
      burnt += at.fire() ? 1 : 0;
      const { data, width: W } = at.dots();
      const dots = new Uint32Array(data.buffer);
      for (const [x, y, w, h] of [at.at.h2, at.at.intro]) {
        const [left, right, top, foot] = [x, x + w, y, y + h].map((v) => Math.round(v / at.s));
        const where = `in a window of ${width}, ${Math.round(at.splash.fell * 100)}% of the way`;
        for (let j = top; j < foot; j += 1) for (let k = left; k < Math.min(W, right); k += 1) assert.equal(dots[j * W + k], 0, where);
        assert.ok(!at.sparks().some((spark) => spark.x > x && spark.x < x + w && spark.y > y && spark.y < y + h), `fire, ${where}`);
      }
    }
    assert.ok(burnt > 5, `${burnt}`);
    assert.equal(at.splash.fell, 1);
  }
});

test('on a phone he falls where somebody who reads on can see him', async () => {
  for (const [width, height] of [[390, 844], [430, 932], [360, 640], [768, 1024], [820, 1180]]) {
    const at = open({ width, height });
    const [end, seen] = [at.at.whole[3] - height, []];
    // A hand's breadth at a time, and a second or so for each
    for (let top = -height; top < end; top += height / 9) {
      at.page.scrollTo(top);
      await at.page.advance(700);
      const { data, width: W } = at.dots();
      const dots = new Uint32Array(data.buffer);
      const rows = [];
      dots.forEach((c, i) => { if (BLUES.has(c)) rows.push(Math.floor(i / W) * at.s); });
      const [first, last] = [Math.min(...rows), Math.max(...rows)];
      const hidden = at.at.panel[1] + at.at.panel[3];
      if (at.splash.fell > 0 && at.splash.fell < 1) seen.push(first > Math.max(top, hidden) && last < top + height);
    }
    assert.ok(seen.length > 4 && seen.filter(Boolean).length >= seen.length - 1, `in a window of ${width} by ${height}: ${seen}`);
  }
});

test('nothing that falls crosses what it says beside the other one', async () => {
  for (const width of [320, 390, 600, 820, 1100, 1241, 1366, 1440, 1920]) {
    const at = open({ width, height: 1000 });
    const from = at.at.drop[1] - 1000;
    const till = at.at.whole[3] - 1000;
    let told = 0;
    for (let i = 0; i < 95; i += 1) {
      // As somebody does who reads on slowly, and then stays
      at.page.scrollTo(from + (till - from) * Math.min(1, i / 36));
      await at.page.advance(100);
      const box = at.noted();
      if (!box) continue;
      told += 1;
      const { data, width: W } = at.dots();
      const dots = new Uint32Array(data.buffer);
      const [left, right, top, foot] = [box.left, box.right, box.top, box.foot].map((v) => Math.round(v / at.s));
      const where = `in a window of ${width}, ${Math.round(at.splash.fell * 100)}% of the way`;
      for (let y = top; y < foot; y += 1) for (let x = left; x < Math.min(W, right); x += 1) assert.equal(dots[y * W + x], 0, where);
      assert.ok(!at.sparks().some(({ x, y }) => x > box.left && x < box.right && y > box.top && y < box.foot), `fire, ${where}`);
    }
    assert.equal(at.splash.fell, 1);
    assert.equal(at.note(), 'The other one has finished loading.');
    assert.ok(told > 5, `${told}`);
  }
});

test('without motion he is home already, at every width', async () => {
  for (const width of WIDTHS) {
    const at = open({ width, height: 1000, calm: true });
    await at.page.advance(900);
    assert.equal(at.splash.fell, 1);
    assert.ok(surrounds(at.dots()) > 0.85, `at ${width}: ${surrounds(at.dots())}`);
    assert.equal(at.fire(), 0);
    assert.equal(at.says(), '');
    assert.equal(at.note(), 'The other one has finished loading.');
    assert.ok(cheers(at.dots()), 'and glad about it');
    const [[x]] = at.page.findAll('.water .type').at(-1).context.written.map(({ at: spot }) => spot);
    assert.ok(x > 0 && x < width);
    assert.ok(at.page.idle, `${width}`);
    assert.deepEqual(at.page.errors, []);
  }
});

test('what they did up there is counted, and sewn onto a patch', async () => {
  const at = open({ calm: true });
  await at.page.advance(500);
  assert.deepEqual(at.run(), { prints: '0', problems: '0 of 3', rooms: '1 of 14', homes: '0', socks: '0 of 1' });
  assert.deepEqual(at.rank(), ['Passenger.', 'You slept most of the way.']);
  const patch = at.page.find('.patch');
  const sewn = at.page.drawn(patch);
  for (let i = 0; i < 1234; i += 1) at.mission.tread();
  at.mission.mend('day');
  at.mission.enter('bridge');
  at.mission.ruin();
  at.mission.findSock();
  await at.page.advance(100);
  assert.deepEqual(at.run(), { prints: '1,234', problems: '1 of 3', rooms: '2 of 14', homes: '1', socks: '1 of 1' });
  assert.deepEqual(at.rank(), ['Crew.', 'They let you press the buttons.']);
  assert.ok(at.page.drawn(patch) > sewn);
  assert.ok(at.page.idle);
});
