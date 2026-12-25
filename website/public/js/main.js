// Opens the stall. The install boards come first, since they are what a visitor
// came for, and a scene that can't open doesn't close the others.
// See docs/distribution/website.md *The page*.
import { Install } from './install.js';
import { show } from './layers.js';
import { Page } from './page.js';
import { Bill } from './ramen/bill.js';
import { Closing } from './ramen/closing.js';
import { Counter } from './ramen/counter.js';
import { Crossing } from './ramen/crossings.js';
import { portrait } from './ramen/folk.js';
import { Heat } from './ramen/heat.js';
import { Kitchens } from './ramen/kitchens.js';
import { Knives } from './ramen/knives.js';
import { Lane } from './ramen/lanes.js';
import { Noodle } from './ramen/noodle.js';
import { Orders } from './ramen/orders.js';
import { Overnight } from './ramen/overnight.js';
import { plate } from './ramen/plates.js';
import { Street } from './ramen/street.js';
import { Tickets } from './ramen/tickets.js';
import { Stage } from './stage.js';

const ramen = new Page(document.querySelector('.ramen'), new Stage());
const bill = new Bill();
/** There is only one, from his pot at the top of the page to whoever has its other end. */
const noodle = new Noodle(ramen);

/** Runs `begin`, and if it can't, says why where only a developer looks. */
function open(begin) {
  try {
    begin();
  } catch (error) {
    console.error(error);
  }
}

const find = (selector) => ramen.root.querySelector(selector);

new Install(ramen, () => {});
open(() => show(find('.face'), portrait(), 3));
for (const canvas of ramen.root.querySelectorAll('.plate')) open(() => plate(ramen, canvas));
open(() => new Street(ramen, find('#top'), bill, noodle));
ramen.root.querySelectorAll('.gap').forEach((strip, i) => open(() => new Crossing(ramen, strip, noodle, i)));
for (const box of ramen.root.querySelectorAll('.lane')) open(() => new Lane(ramen, box, noodle));
open(() => new Kitchens(ramen, find('#kitchens')));
open(() => new Counter(ramen, find('#bowl'), bill));
open(() => new Orders(ramen, find('#orders'), bill));
open(() => new Heat(ramen, find('#heat'), bill));
open(() => new Knives(ramen, find('#hands')));
open(() => new Overnight(ramen, find('#hands')));
open(() => new Tickets(ramen, find('#tickets'), bill));
open(() => new Closing(ramen, find('#closing'), bill, noodle));
