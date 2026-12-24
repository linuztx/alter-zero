// Opens the camp. The install boards come first, since they are what a visitor
// came for, and a scene that can't open doesn't close the others.
// See docs/distribution/website.md *The page*.
import { Bag } from './camp/bag.js';
import { Camera } from './camp/camera.js';
import { Fire } from './camp/fire.js';
import { Hill } from './camp/hill.js';
import { Photo } from './camp/photo.js';
import { Pitches } from './camp/pitches.js';
import { Signs } from './camp/signs.js';
import { Stove } from './camp/stove.js';
import { Tent } from './camp/tent.js';
import { Trail } from './camp/trail.js';
import { Install } from './install.js';
import { Page } from './page.js';
import { Stage } from './stage.js';

const camp = new Page(document.querySelector('.camp'), new Stage());

function open(Scene, place) {
  try {
    return new Scene(camp, place && camp.root.querySelector(place));
  } catch (error) {
    console.error(error);
    return null;
  }
}

let hill = null;
let photo = null;
/** Whoever takes a command is cheered at the top and gets into the picture at the end. */
new Install(camp, () => {
  hill?.cheer();
  photo?.join();
});
open(Signs);
hill = open(Hill, '.hill');
open(Trail);
open(Pitches, '#sites');
open(Bag, '#bag');
open(Tent, '#stories');
open(Fire, '#fire');
open(Camera, '#night');
open(Stove, '#stove');
photo = open(Photo, '#here');
