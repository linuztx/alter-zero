// How far it is to go home, wherever on the page somebody is. See
// docs/distribution/website.md *The page*.
import { say } from '../page.js';
import { clamp, lerp } from '../pixels.js';

/** Kilometres to go from the ground, from the end of his rope and from the far side. */
const [GROUND, ORBIT, BEYOND] = [384400, 384290, 387900];
/** How long the sign stays after the page has stopped, in ms. */
const STAYS = 1700;

/**
 * Kilometres to go on the line `y` of the page, whose sections begin where
 * `places` says. At the last one he falls, and `fell` says how far, from 0 to 1.
 */
export function kilometres(y, { rope, far, radio, splash }, fell = 0) {
  let km = GROUND;
  const stops = [[rope - 250, GROUND], [rope + 260, ORBIT], [far + 60, ORBIT], [far + 420, BEYOND], [radio - 80, BEYOND], [radio + 260, GROUND]];
  for (let i = 1; i < stops.length; i += 1) {
    const [[from, near], [to, next]] = [stops[i - 1], stops[i]];
    if (y >= from && y < to) km = lerp(near, next, clamp((y - from) / (to - from), 0, 1));
  }
  if (y > splash - 200) km = Math.min(km, GROUND * (1 - fell) ** 2);
  if (km > 1000) return Math.round(km / 10) * 10;
  return fell > 0.98 ? 0 : Math.round(km);
}

export class Away {
  constructor(page, sign) {
    [this.page, this.sign, this.fell] = [page, sign, 0];
    this.sections = Object.fromEntries(['rope', 'far', 'radio', 'splash'].map((id) => [id, page.root.querySelector(`#${id}`)]));
    sign.hidden = false;
    sign.dataset.show = true;
    addEventListener('scroll', () => this.measure(), { passive: true });
    this.measure();
  }

  /** He has come so far down, from 0 to 1. */
  fall(fell) {
    this.fell = fell;
    this.measure();
  }

  /** Counts again, and shows itself to somebody who is on their way. */
  measure() {
    const { page, sign, sections } = this;
    const y = page.reading;
    const places = Object.fromEntries(Object.entries(sections).map(([id, section]) => [id, page.topOf(section)]));
    const km = kilometres(y, places, this.fell);
    say(sign, km ? `${km.toLocaleString('en-US')} km from home` : 'Home again');
    if (Math.abs(y - (this.y ?? y)) > 2) {
      sign.dataset.show = true;
      page.later('away', STAYS, () => { sign.dataset.show = false; });
    }
    this.y = y;
  }
}
