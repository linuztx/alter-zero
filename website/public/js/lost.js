// The page that isn't there. See docs/distribution/website.md *The page*.
import { embers } from './dungeon/fire.js';
import { flameOf, guide } from './dungeon/folk.js';
import { HUE, Room, kindle, lamp } from './dungeon/light.js';
import { manners, mimic, stand } from './dungeon/mimic.js';
import { SPEECH, bubble } from './dungeon/speech.js';
import { bricks, moss, paving, pillar } from './dungeon/stone.js';
import { Wisp } from './dungeon/wisp.js';
import { Layers } from './layers.js';
import { CREST } from './mascots.js';
import { Page } from './page.js';
import { FONT } from './paints.js';
import { rnd } from './pixels.js';
import { Stage, within } from './stage.js';

const lost = new Page(document.querySelector('.lost'), new Stage());
const scene = lost.root.querySelector('.scene');
const layers = new Layers(lost, scene);
const room = new Room();
const wisp = new Wisp(lost, scene);
let looked = -Infinity;

/** An empty cellar, somewhere nobody was meant to find. */
function cellar(P, floor, middle) {
  bricks(P, 0, 0, P.w, floor, 'vault', { wide: 16, high: 8, seed: 4 });
  for (let x = middle % 110; x < P.w + 55; x += 110) if (Math.abs(x - middle) > 60) pillar(P, x, 0, floor + 2, 'vault');
  moss(P, 0, 0, P.w, floor, P.w / 3, 11);
  paving(P, floor, P.h - floor, 'vault');
}

/** What flies out of its mouth. */
function crumbs(g, x, y, t) {
  g.font = `700 18px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = '#fff6d8';
  for (let i = 0; i < 11; i += 1) {
    const age = (t / 700 + rnd(i, 3)) % 1;
    const side = (rnd(i, 1) - 0.5) * 230;
    g.globalAlpha = 1 - age;
    g.fillText(".,'`:"[i % 5], x + side * (0.3 + age * 0.7), y - 34 * Math.sin(age * Math.PI) + age * 96);
  }
  g.globalAlpha = 1;
}

lost.stage.play(scene, 16, (t, still) => {
  const { w, h, s, W, H, sheets: [P] } = layers.begin();
  const small = s < 4;
  const floor = H - (small ? 30 : 34);
  const feet = floor + 14;
  const at = stand(W);
  const [mouseX, mouseY] = within(scene, lost.pointer);
  if (Math.hypot(mouseX / s - at.chest, mouseY / s - feet + 26) < 40) looked = t;
  const does = manners(t, t - looked, still);

  const torch = flameOf(at.him, feet, 1);
  room.show(P, t, [floor], (day) => cellar(day, floor, Math.round(W / 2)), [lamp(torch.x, torch.y, small ? 84 : 116, 1.15, HUE.fire, 0)]);
  wisp.fly(w, h, t, still);
  kindle(P, room.day, wisp.light(s, small ? 26 : 40));
  mimic(P, at.chest, feet, does);
  guide(P, at.him, feet + 2, still ? 0 : t, { art: !still && Math.floor(t / 360) % 12 === 0 ? CREST.shut : CREST.right });
  wisp.draw(P, s, t);
  layers.show();

  const g = layers.type();
  if (!still) embers(g, torch.x * s, torch.y * s, t, 5);
  if (does.chews) crumbs(g, at.chest * s, (feet - 34) * s, t);
  if (does.burps) bubble(g, 'burp', at.chest * s, (feet - 57) * s - SPEECH.h, { room: w });
});
