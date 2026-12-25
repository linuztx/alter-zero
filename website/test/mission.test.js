import test from 'node:test';
import assert from 'node:assert/strict';
import { Mission } from '../public/js/moon/mission.js';

test('whoever only looked out of the window has done nothing but see the first room', () => {
  const mission = new Mission();
  assert.deepEqual([mission.prints, mission.rooms.size, mission.mended.size, mission.homes, mission.sock], [0, 1, 0, 0, false]);
  assert.equal(mission.rank.name, 'Passenger');
});

test('everything is counted once, and whoever listens hears only of what is new', () => {
  const mission = new Mission();
  const heard = [];
  mission.listen(() => heard.push([mission.rooms.size, mission.mended.size]));
  mission.enter('plan');
  mission.enter('safe');
  mission.enter('safe');
  mission.mend('day');
  mission.mend('day');
  assert.deepEqual(heard, [[2, 0], [2, 1]]);
  mission.tread();
  mission.tread();
  mission.ruin();
  assert.deepEqual([mission.prints, mission.homes], [2, 1]);
  assert.equal(heard.length, 5);
});

test('a sock is only found once, and so is a radio station that anybody can hear', () => {
  const mission = new Mission();
  let heard = 0;
  mission.listen(() => { heard += 1; });
  mission.findSock();
  mission.findSock();
  mission.tune();
  mission.tune();
  assert.ok(mission.sock && mission.tuned);
  assert.equal(heard, 2);
});

test('the far side is known when somebody went all the way round, or all of it was found by hand', () => {
  const mission = new Mission();
  mission.search(false);
  assert.deepEqual([mission.searched, mission.charted], [true, false]);
  mission.search(true);
  mission.search(false);
  assert.ok(mission.charted, 'and it stays known');
});

test('whoever tries most of it comes home with a better rank', () => {
  const mission = new Mission();
  const names = [mission.rank.name];
  const doings = [
    () => mission.jump(), () => mission.launch(), () => { mission.enter('safe'); mission.enter('pot'); }, () => mission.mend('planet'),
    () => mission.work(), () => mission.search(false), () => mission.tune(),
  ];
  for (const what of doings) {
    what();
    names.push(mission.rank.name);
  }
  assert.deepEqual(names, ['Passenger', 'Passenger', 'Crew', 'Crew', 'Crew', 'Crew', 'Commander', 'Commander']);
  assert.match(mission.rank.why, /window seat/);
});

test('a jump and a walk are the same kind of thing, and so are a job done and a home lost', () => {
  const [walker, jumper] = [new Mission(), new Mission()];
  walker.tread();
  walker.jump();
  walker.work();
  walker.ruin();
  jumper.jump();
  jumper.work();
  assert.equal(walker.done, 2);
  assert.equal(jumper.done, 2);
});
