import test from 'node:test';
import assert from 'node:assert/strict';
import { Bill, clock, lineFor } from '../public/js/ramen/bill.js';

test('whoever only looked has nothing on their bill, but the light was on', () => {
  const bill = new Bill();
  assert.deepEqual([bill.bowls, bill.toppings, bill.cooked, bill.tickets, bill.burnt], [0, 0, 0, 0, 0]);
  assert.match(lineFor(bill), /not touched anything/);
});

test('everything a guest has is counted once, however often they pick the same topping', () => {
  const bill = new Bill();
  const heard = [];
  bill.listen(() => heard.push([bill.bowls, bill.toppings]));
  bill.serve();
  bill.taste(['egg', 'nori']);
  bill.taste(['nori']);
  bill.taste(['corn', 'nori']);
  bill.cook();
  bill.buy();
  bill.buy();
  assert.deepEqual([bill.bowls, bill.toppings, bill.cooked, bill.tickets], [1, 3, 1, 2]);
  // Nobody hears about what they know already
  assert.deepEqual(heard.slice(0, 3), [[1, 0], [1, 2], [1, 3]]);
  assert.match(lineFor(bill), /open all night/);
});

test('the heat goes on the bill as chillies', () => {
  const bill = new Bill();
  const marks = {};
  for (const mode of ['manual', 'edit', 'auto', 'master']) {
    bill.heat(mode);
    marks[mode] = `${bill.hot.count} ${bill.hot.what}`;
  }
  assert.deepEqual(marks, { manual: '0 Chillies', edit: '1 Chilli', auto: '2 Chillies', master: '1 Volcano' });
});

test('all twelve toppings are worth a handshake, and a burnt kitchen is worth a lie', () => {
  const bill = new Bill();
  bill.taste(Array.from({ length: 12 }, (_, i) => `topping ${i}`));
  assert.match(lineFor(bill), /All twelve/);
  bill.burn();
  assert.match(lineFor(bill), /it was the cat/);
  assert.equal(bill.burnt, 1);
});

test('time at the counter is told in minutes and seconds', () => {
  assert.deepEqual([0, 999, 61000, 754321, 3600000].map(clock), ['0:00', '0:00', '1:01', '12:34', '60:00']);
});
