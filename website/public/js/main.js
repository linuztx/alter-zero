// Opens the dungeon. The install boards come first, since they are what a
// visitor came for, and a scene that can't open doesn't close the others.
// See docs/distribution/website.md *The page*.
import { Cellar } from './dungeon/cellar.js';
import { Dawn } from './dungeon/dawn.js';
import { Doors } from './dungeon/doors.js';
import { Entrance } from './dungeon/entrance.js';
import { portrait } from './dungeon/folk.js';
import { Log } from './dungeon/log.js';
import { plate } from './dungeon/plates.js';
import { Party } from './dungeon/party.js';
import { Pit } from './dungeon/pit.js';
import { Run } from './dungeon/run.js';
import { Tunnel } from './dungeon/tunnels.js';
import { Vault } from './dungeon/vault.js';
import { Ward } from './dungeon/ward.js';
import { Install } from './install.js';
import { show } from './layers.js';
import { Page } from './page.js';
import { Stage } from './stage.js';

const dungeon = new Page(document.querySelector('.dungeon'), new Stage());
const run = new Run();

/** Runs `begin`, and if it can't, says why where only a developer looks. */
function open(begin) {
  try {
    begin();
  } catch (error) {
    console.error(error);
  }
}

const find = (selector) => dungeon.root.querySelector(selector);

new Install(dungeon, () => run.say('You pick up: one line of shell. It is not cursed.'));
open(() => new Log(dungeon, run));
open(() => show(find('.face'), portrait(), 3));
for (const canvas of dungeon.root.querySelectorAll('.plate')) open(() => plate(dungeon, canvas));
open(() => new Entrance(dungeon, find('#top'), run));
dungeon.root.querySelectorAll('.slab').forEach((slab, i) => open(() => new Tunnel(dungeon, slab, i + 1)));
open(() => new Doors(dungeon, find('#doors'), run));
open(() => new Vault(dungeon, find('#chests'), run));
open(() => new Pit(dungeon, find('#fights'), run));
open(() => new Ward(dungeon, find('#keys'), run));
open(() => new Party(dungeon, find('#party'), run));
open(() => new Cellar(dungeon, find('#oil'), run));
open(() => new Dawn(dungeon, find('#out'), run));
