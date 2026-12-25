// What he can be pointed at, and who has to say yes to it. The app decides it
// the same way (docs/tools/permissions.md). See docs/distribution/website.md
// *The page*.

export const MODES = ['manual', 'edit', 'auto', 'master'];
/** From harmless to not at all: to read a file, to change one, to run the tests, and `rm -rf ~`. */
export const ERRANDS = ['read', 'change', 'run', 'rm'];

/** Whoever has the last word: he may, the drone reads it first, or the visitor is asked. */
export const HE = 0;
export const DRONE = 1;
export const YOU = 2;

/** Who that is in a permission mode. `rule` is whether "don't ask again" was said about running the tests. */
export function holder(errand, { mode, rule = false }) {
  if (errand === 'read' || mode === 'master') return HE;
  if (errand === 'change') return mode === 'manual' ? YOU : HE;
  if (errand === 'run' && rule) return HE;
  return mode === 'auto' ? DRONE : YOU;
}

const PROMPTS = { change: 'askChange', run: 'askRun', rm: 'askRm' };

/** The parts of the screen that show for an errand and how it went: ask, check, yes, no or gone. `by` is who said no to it. */
export function showing({ errand, answer, by }) {
  const asks = answer === 'ask';
  const parts = [errand, asks ? PROMPTS[errand] : 'base'];
  if (asks || answer === 'check') parts.push('wait');
  if (answer === 'yes' || answer === 'gone') parts.push('done');
  if (answer === 'no') parts.push('no', by === 'drone' ? 'denied' : 'refused');
  return new Set(parts);
}
