// Opens the fair. The tickets come first, since they are what a visitor came
// for, and a stall that can't open doesn't close the others.
// See docs/distribution/website.md *The page*.
import { Fair } from './fair.js';
import { Install } from './install.js';
import { Stage } from './stage.js';
import { Bugs } from './stalls/bugs.js';
import { ClawMachine } from './stalls/claw.js';
import { Derby } from './stalls/derby.js';
import { Gate } from './stalls/gate.js';
import { Night } from './stalls/night.js';
import { Rides } from './stalls/rides.js';
import { Show } from './stalls/show.js';
import { Sky } from './stalls/sky.js';
import { Rider } from './stalls/slide.js';
import { Striker } from './stalls/striker.js';
import { Tokens } from './stalls/tokens.js';

const fair = new Fair(document.querySelector('.fair'), new Stage());

function open(Stall, place) {
  try {
    return new Stall(fair, fair.root.querySelector(place));
  } catch (error) {
    console.error(error);
    return null;
  }
}

let gate = null;
new Install(fair, () => gate?.cheer());
open(Sky, '.sky');
open(Rider, '.rider');
gate = open(Gate, '.gate');
open(Derby, '#derby');
open(Striker, '#striker');
open(Show, '#show');
open(Bugs, '#bugs');
open(Rides, '#rides');
open(Tokens, '#tokens');
open(Night, '#closing');
open(ClawMachine, '#home');
