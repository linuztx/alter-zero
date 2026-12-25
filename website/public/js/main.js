// Opens the landing site. The install boards come first, since they are what a
// visitor came for, and a scene that can't open doesn't close the others.
// See docs/distribution/website.md *The page*.
import { Install } from './install.js';
import { show } from './layers.js';
import { Away } from './moon/away.js';
import { Farside } from './moon/farside.js';
import { Houston } from './moon/houston.js';
import { Landing } from './moon/landing.js';
import { Leap } from './moon/leaps.js';
import { Mission } from './moon/mission.js';
import { Pads } from './moon/pads.js';
import { Ship } from './moon/ship.js';
import { plate } from './moon/plates.js';
import { Radio } from './moon/radio.js';
import { Rope } from './moon/rope.js';
import { Splash } from './moon/splash.js';
import { portrait } from './moon/suits.js';
import { Page } from './page.js';
import { Stage } from './stage.js';

const moon = new Page(document.querySelector('.moon'), new Stage());
const mission = new Mission();

/** Runs `begin`, and if it can't, says why where only a developer looks. */
function open(begin) {
  try {
    begin();
  } catch (error) {
    console.error(error);
  }
}

const find = (selector) => moon.root.querySelector(selector);

new Install(moon, () => {});
open(() => show(find('.face'), portrait(), 3));
for (const canvas of moon.root.querySelectorAll('.plate')) open(() => plate(moon, canvas));
open(() => new Landing(moon, find('#top'), mission));
for (const strip of moon.root.querySelectorAll('.strip')) open(() => new Leap(moon, strip));
open(() => new Pads(moon, find('#pads'), mission));
open(() => new Ship(moon, find('#ship'), mission));
open(() => new Houston(moon, find('#houston'), mission));
open(() => new Rope(moon, find('#rope'), mission));
open(() => new Farside(moon, find('#far'), mission));
open(() => new Radio(moon, find('#radio'), mission));
open(() => {
  const away = new Away(moon, find('.away'));
  new Splash(moon, find('#splash'), mission, (fell) => away.fall(fell));
});
