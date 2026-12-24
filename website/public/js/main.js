// Opens the sea. The command comes first, since it is what a visitor came for,
// and a scene that can't open doesn't close the others.
// See docs/distribution/website.md *The page*.
import { Bell } from './depths/bell.js';
import { Bottle } from './depths/bottle.js';
import { Cave } from './depths/cave.js';
import { Helmet } from './depths/helmet.js';
import { Porthole } from './depths/porthole.js';
import { Ropes } from './depths/ropes.js';
import { Seabed } from './depths/seabed.js';
import { Surface } from './depths/surface.js';
import { Tether } from './depths/tether.js';
import { Water } from './depths/water.js';
import { Whale } from './depths/whale.js';
import { Dive } from './dive.js';
import { Install } from './install.js';
import { Stage } from './stage.js';

const dive = new Dive(document.querySelector('.dive'), new Stage());

function open(Scene, place) {
  try {
    new Scene(dive, dive.root.querySelector(place));
  } catch (error) {
    console.error(error);
  }
}

new Install(dive, () => dive.cheer());
open(Water, '.water');
open(Surface, '.hero');
open(Bell, '.bell');
open(Ropes, '#bench');
open(Whale, '.whale');
open(Porthole, '#clear');
open(Tether, '#line');
open(Cave, '#dark');
open(Helmet, '#air');
open(Bottle, '#alone');
open(Seabed, '#install');
