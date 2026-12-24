// The funfair: a page with a slide down its right margin.
// See docs/distribution/website.md *The page*.
import { Page } from './page.js';
import { mastFor } from './stalls/slide.js';

export class Fair extends Page {
  /** Where the slide stands, or nothing on a page too narrow for one. */
  get mast() { return mastFor(this.width, this.height); }
}
