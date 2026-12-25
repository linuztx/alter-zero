// Who goes round the far side, and which way. Eight times round is all of it, for
// one of them, or for four at once in a quarter of the time. See
// docs/distribution/website.md *The page*.

/** How long one takes, in ms, and how far a scout's lamp reaches, as a share of the ball's radius. */
export const ROUND = 1050;
export const LAMP = 0.178;
const ROUNDS = 8;

export const SCOUTS = ['bloom', 'sprout', 'twin', 'skiter'];
/** Where on the edge of the ball they sit when they are back, as angles. One alone has it to himself. */
const SEATS = [-2.67, -1.5, -0.985, -0.47];
const ALONE = -1.2;

/** Who goes round on this `run`, the rounds each of them has, and where they sit afterwards. */
export function team(run) {
  if (run === 'one') return [{ who: 'crest', from: 0, to: ROUNDS, seat: ALONE }];
  const each = ROUNDS / SCOUTS.length;
  return SCOUTS.map((who, i) => ({ who, from: i * each, to: (i + 1) * each, seat: SEATS[i] }));
}

/** How long everybody on a run is away. */
export const lasts = (run) => (ROUND * ROUNDS) / team(run).length;

/** How far past the edge they turn round, in dots, how far their way leans, and how many steps there are in a round. */
const [TURN, LEAN, STEPS] = [13, -0.2, 40];

const ways = new Map();

/** The way from the start of one round to the end of another, for a ball that is `R` dots to its edge: `[x, y, 1 or -1]` from its middle, the last one for which way they face. */
export function way(R, from, to) {
  const key = [R, from, to].join();
  if (ways.has(key)) return ways.get(key);
  const steps = [];
  const [cos, sin] = [Math.cos(LEAN), Math.sin(LEAN)];
  for (let round = from; round < to; round += 1) {
    const y = (-1 + (2 * round + 1) / ROUNDS) * R * 0.98;
    const half = Math.sqrt(Math.max(0, R * R - y * y)) + TURN;
    const turn = (round - from) % 2 ? -1 : 1;
    for (let i = 0; i <= STEPS; i += 1) {
      const u = (i / (STEPS / 2) - 1) * turn;
      const [a, b] = [u * half, y + (1 - u * u) * R * 0.05];
      steps.push([a * cos - b * sin, a * sin + b * cos, turn]);
    }
  }
  ways.set(key, steps);
  return steps;
}
