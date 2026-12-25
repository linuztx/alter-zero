import test from 'node:test';
import assert from 'node:assert/strict';
import { Board, FINDS, HELPERS, MAPS, THINGS } from '../public/js/dungeon/map.js';
import { CAST } from '../public/js/mascots.js';

const BOTH = Object.keys(MAPS);
const squares = (board) => [...board.signs.keys()].filter((q) => board.signs[q] !== ' ');
const sizes = { wide: [92, 22], tall: [30, 37] };

test('there is one map for wide pages and one for narrow ones, with the same eight places on both', () => {
  assert.deepEqual(BOTH, ['wide', 'tall']);
  for (const name of BOTH) {
    const board = new Board(name);
    assert.deepEqual([board.columns, board.rows], sizes[name]);
    assert.deepEqual([...board.finds.values()].sort(), Object.keys(FINDS));
    // A place is named after the folder it lies in
    for (const [q, letter] of board.finds) assert.ok(FINDS[letter].startsWith(board.rooms[board.room[q]].name), `${FINDS[letter]} in ${name}`);
    for (const sign of board.things.values()) assert.ok(THINGS[sign], `${sign} in ${name}`);
  }
  // The wide map has room for docs/ too, where the scroll is
  assert.deepEqual(new Set(new Board('wide').things.values()), new Set(Object.keys(THINGS)));
});

test('every folder opens on a way, and everything on the floor can be walked to', () => {
  for (const name of BOTH) {
    const board = new Board(name);
    for (const q of [...board.finds.keys(), ...board.things.keys()]) {
      const way = board.way(board.start, q);
      assert.equal(way.at(-1), q);
      let at = board.start;
      for (const next of way) {
        assert.ok(board.beside(at).includes(next), 'a step goes to the next square');
        assert.ok(board.floor[next], 'nobody walks through a wall');
        at = next;
      }
    }
    assert.ok(squares(board).some((q) => board.signs[q] === '+'), 'there are doors');
  }
});

test('the turns it takes are as few as there can be, for one and for four', () => {
  const least = { wide: [231, 59], tall: [198, 60] };
  for (const name of BOTH) {
    const board = new Board(name);
    const places = [...board.finds.keys()];
    const far = places.map((from) => places.map((to) => board.way(from, to).length));
    const first = places.map((q) => board.way(board.start, q).length);
    // The shortest round past every set of places, and then the best way to share them out
    const all = 2 ** places.length - 1;
    const round = Array.from({ length: all + 1 }, () => places.map(() => Infinity));
    places.forEach((_, i) => { round[1 << i][i] = first[i]; });
    for (let set = 1; set <= all; set += 1) {
      places.forEach((_, i) => places.forEach((__, j) => {
        if (set & (1 << j)) return;
        round[set | (1 << j)][j] = Math.min(round[set | (1 << j)][j], round[set][i] + far[i][j]);
      }));
    }
    const one = round.map((ends, set) => (set ? Math.min(...ends) : 0));
    let shared = one;
    for (let helper = 1; helper < 4; helper += 1) {
      shared = shared.map((_, set) => {
        let best = shared[set];
        for (let part = set; part; part = (part - 1) & set) best = Math.min(best, Math.max(one[part], shared[set ^ part]));
        return best;
      });
    }
    assert.deepEqual([one[all], shared[all]], least[name], name);
    for (const [kind, turns] of [['alone', least[name][0]], ['split', least[name][1]]]) {
      board.send(kind);
      assert.equal(board.turns, turns, `${kind} on the ${name} map`);
    }
  }
});

test('nobody ends a round in front of the name of a folder', () => {
  // The map in a window, and how big a dot is there
  const drawn = { wide: [1296, 474, 4], tall: [366, 648, 3] };
  for (const name of BOTH) {
    const board = new Board(name);
    const [width, height, dot] = drawn[name];
    const [wide, high] = [width / board.columns, height / board.rows];
    const places = new Map([...board.finds].map(([q, letter]) => [letter, q]));
    // How far a mascot reaches from the middle of its square, to a side and up when it hops. Crest has a torch as well.
    for (const [kind, side, tall] of [['alone', 14, 18], ['split', 10, 13]]) {
      for (const letters of board[kind]) {
        const q = places.get(letters.at(-1));
        const room = board.rooms[board.room[q]];
        const aside = Math.abs((q % board.columns) + 0.5 - room.x - room.w / 2) * wide;
        const under = (Math.floor(q / board.columns) + 0.5 - room.y - 1) * high;
        const clear = aside >= side * dot + (room.name.length * high * 0.45) / 2 || under >= tall * dot;
        assert.ok(clear, `${kind}, the ${name} map: ${room.name} is hidden at the end of ${letters}`);
      }
    }
  }
});

test('he goes alone, or stays where he is while four friends run', () => {
  const board = new Board('wide');
  board.send('alone');
  assert.deepEqual(board.crew.map(({ who }) => who), ['crest']);
  board.advance(40);
  assert.notEqual(board.me, board.start);
  board.advance(board.turns);
  assert.equal(board.found.size, 8);

  board.send('split');
  assert.equal(board.found.size, 0);
  assert.deepEqual(board.crew.map(({ who }) => who), HELPERS);
  for (const who of HELPERS) assert.ok(CAST[who]);
  const told = [];
  for (let turn = 1; turn <= board.turns; turn += 1) told.push(...board.advance(turn));
  assert.equal(board.me, board.start);
  // Each place is told of once, by whoever came by first
  assert.deepEqual([...told].sort((a, b) => a - b), [...board.finds.keys()].sort((a, b) => a - b));
});

test('a room is seen as soon as somebody stands in it, and what was seen stays', () => {
  const board = new Board('wide');
  const lit = () => squares(board).filter((q) => board.seen[q]);
  const start = lit();
  assert.ok(start.every((q) => board.room[q] === board.room[board.start]));
  assert.ok(board.percent > 0 && board.percent < 15);
  const [src] = [...board.finds].find(([, letter]) => letter === 'a');
  const way = board.way(board.start, src);
  // A passage shows only the squares around whoever is in it
  board.step(way[7]);
  assert.ok(lit().length - start.length < 12, `${lit().length - start.length} squares of a passage`);
  assert.equal(board.found.size, 0);
  way.forEach((q) => board.step(q));
  assert.deepEqual([...board.found], ['a'], 'a place he walks to himself counts too');
  assert.ok(squares(board).filter((q) => board.room[q] === board.room[src]).every((q) => board.seen[q]));
  board.send('split');
  board.advance(board.turns);
  assert.ok(board.percent > 85 && board.percent <= 100, `${board.percent}%`);
});

test('a press on a wall sends him to the floor beside it, and one far from any floor sends him nowhere', () => {
  const board = new Board('wide');
  const corner = 14; // the top left corner of src/
  assert.equal(board.signs[corner], '-');
  const near = board.nearest(corner);
  assert.ok(board.floor[near]);
  assert.equal(board.room[near], board.room[corner]);
  assert.equal(board.nearest(board.start), board.start);
  assert.equal(board.nearest(0), -1);
});
