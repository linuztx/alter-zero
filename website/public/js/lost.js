// The page for an address that isn't there: the dark, a light, and nobody in it.
// See docs/distribution/website.md *The page*.
import { Cave } from './depths/cave.js';
import { Water } from './depths/water.js';
import { Dive } from './dive.js';
import { clamp } from './pixels.js';
import { Stage } from './stage.js';

/** The bottom of the sea, with no surface above it. */
class Bottom extends Dive {
  get shade() {
    const { height } = this;
    return (y) => 6.5 + clamp(y / height, 0, 1) * 3;
  }
}

const bottom = new Bottom(document.querySelector('.dive'), new Stage());
new Water(bottom, bottom.root.querySelector('.water'));
new Cave(bottom, bottom.root);
