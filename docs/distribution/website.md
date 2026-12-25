# The website

**One page, a dungeon in fat pixels, that says what Alter Zero is and hands
over the install command.** It lives in `website/`, is meant for
`alterzero.dev`, and is plain files: no framework, no build step, nothing to
install, and nothing loaded from anywhere else. What is committed in
`website/public/` is what a visitor gets.

The theme is the pitch: an old codebase is a dark place, and it pays to go in
light. Crest carries a torch down through one and comes out into a sunrise, and
every floor shows one thing about the app that is true: the gates go up as fast
as the agents start, the bridges sag by what they hold in memory, the keys hang
with whoever may turn them in each permission mode, the lamp oil is the
providers `/login` takes. A visitor who plays with it has read the page.

## The page

One floor to a section, from the entrance to the way out (`main.js` opens them
in that order). Between two floors the rock is cut open (`tunnels.js`): Crest
takes the stairs, a mine cart or a slide as the page is read. Each layer is
older than the one above it, with a year, a comment of its time and something
that got stuck in it (`relics.js`), and the last one leads up into today.

| Section | What it says | What there is to do | Drawn by |
| --- | --- | --- | --- |
| Dark codebase? Go in light. | what Alter Zero is, and the install command | pick a system, copy, fix a bug of 14,000 lines that was one missing semicolon | `entrance.js`, `ladybird.js` |
| Four doors, one lever | the benchmark: startup, idle memory, idle CPU, CPU while typing, and the whole table | pull the lever, slowly or at real speed, pick another measurement | `doors.js` with `gates.js`, `bridges.js`, `fires.js` |
| Open everything | twelve features, one to a chest, and two chests that hold something else | open them, one by one or all at once | `vault.js`, `chests.js`, `loot.js` |
| Known monsters | what it looks like at work, in three fights with a classic bug | pick a monster, read its page, send him in | `pit.js`, `monsters.js` |
| Who holds the keys? | the four permission modes, and `alter-zero -p` with cron | pick a mode, try each key in it, answer what he asks | `ward.js`, `keys.js`, `owl.js` |
| Go on, split the party | subagents | send him alone or with his friends, walk him across the map | `party.js`, `map.js` |
| The torch burns anything | every provider, by how you connect | pour one on the fire | `cellar.js`, `oils.js`, `bottles.js`, `blaze.js` |
| Take him with you | the install command again, the score, how to uninstall, and the links | copy it, see how the run went, go round again | `dawn.js`, `sky.js` |

These are in `website/public/js/dungeon/`, and share what the place is built of
(`stone.js`), what lights it (`light.js`, `fire.js`), who is down there
(`folk.js`), what words are written on (`plates.js`, `speech.js`) and how a
thing is made of code (`code.js`). `main.js` starts the install command first,
since it is what a visitor came for, and a scene that can't open doesn't close
the others. `404.html` is a chest with teeth that has eaten the page
(`lost.js`, `mimic.js`) and is only a chest whenever somebody looks, with a way
back.

**The bar at the foot of the window** (`log.js`) says what happened last, how
many bugs and chests are done, and which floor this is, so that nobody has to
wonder how far down a long page they are. It counts a visitor's run (`run.js`),
which the sheet outside adds up to a rank. A run lasts as long as the page is
open, and is stored nowhere.

**The visitor has a light too** (`wisp.js`): a small cold spark that goes where
the pointer goes, and wanders where there is none. Some of what is scratched
into the walls can only be read by it, and the Heisenbug is never where it
shines.

**The fights** are made up, but the screen that tells them is the app's own:
the wording, the glyphs and the colours were copied from real sessions run in a
terminal, down to the two rows of the footer. A `●` in front of the agent's own
words is the colour of its text, and only a finished tool's is green, as in
`src/ui/theme.rs`. Where he tries the keys, the prompts, the answers they offer
and the refusals are the app's too, word for word. The page's test holds all of
that to the source, so a replay can't drift into an approximation. Three things
differ on purpose, because the app's own are hard to read this small: the dim
grey is a shade lighter, so are the numbers and punctuation of a changed line,
and the ground under the characters that changed is a shade darker.

## Facts live once

The page may joke, but it may not be wrong. `website/public/js/facts.js` holds
the benchmark and the install commands, and `website/test/` reads the
repository to check the page against it:

- the benchmark, the versions and the results table are the README's, and the
  machine they were measured on is the one in `docs/performance/startup.md`;
- the install commands are the README's, word for word, and how to uninstall is
  what `docs/guides/installation.md` says;
- there is oil for every provider in `providers.toml`, on the shelf for how you
  connect to it, and none for one the app doesn't have;
- the permission modes are `PermissionMode`'s, `auto` marked as the default;
- the cron example is the one in `docs/guides/scripting-and-ci.md`, and the
  slash commands and keys are in `docs/guides/commands-and-keys.md`;
- the mascots, their blinks and Crest's steps are the app's own frames, from
  `src/app/mascot.rs` and `src/app/mascot_motion.rs`;
- the screens have the app's words, colours and glyphs, bullet for bullet, and a
  diff adds up to what its header says;
- every link into the repository names a file that is there.

So a change to any of those fails `node --test` in `website/` until the page
says the same. The benchmark names the version that was measured. The banner on
the app's screen names the one the session was recorded with, as a screenshot
would, and no test asks for a newer one: otherwise every release would have to
wait for the website.

## The install command

The page shows the README's command, which works today. Served from
`alterzero.dev` it shows the short one instead:

```bash
curl -fsSL https://alterzero.dev/install.sh | sh
```

```powershell
irm https://alterzero.dev/install.ps1 | iex
```

Those two addresses are redirects to the scripts on `main`
(`website/public/_redirects`), so the site never holds a second copy of an
installer, and a fix to one needs no deploy. `facts.js`'s `commandsFor`
decides by the page's own host name: a preview, a fork or a copy on another
address never hands out a command that isn't served there.

`install.js` works every place the command is handed out. It starts on the
visitor's system, a system picked in one place is picked in all of them, and
where the browser won't copy, the command is selected and the button says which
keys to press. Whatever else carries a `data-os`, as the ways to uninstall do, is
shown to that system alone.

## How it is drawn

Every picture is painted by code on a `<canvas>`, in fat pixels: a sheet of 3 or
4 CSS pixels to the dot (`Pix` in `pixels.js`), shaded by ordered dithering
between a few inks (`pickInk`). Sprites are typed as rows of letters, and each
letter is one of the page's inks (`paints.js`). The mascots are the app's block
art, drawn a quarter cell to the dot. Whatever is made of code down there is
made of type instead: the big bug, the monsters, the map, the fire in the cellar
and the sun outside are characters, as a terminal would draw them. A creature is
shaded by the torch in front of it, and printed heavier where it turns to the
light (`code.js`). A row of it goes down as one word, which a small picture then
gives its colours, because a letter at a time takes fifty times as long.

**Light.** A room is painted as if by day, and its lamps decide how much of that
can be seen (`light.js`). A lamp's light falls off in eight steps that are woven
into each other, so its edge is made of dots like everything else. What a visitor
has to find is drawn after that, in its own colours: Crest, his friends, the
chests, the keys and the bottles are as bright in the dark as they are by a
torch.

Crest's blue is close to what is left of a wall at night, so he would be lost on
it. He is drawn with a dark seam wherever he turns up (`mascot`'s `seam`), which
fills his eyes too. A test finds him in the finished pictures: what is round him
has to be dark.

**Words** stay words. The headlines, the names on the chests and the commands on
the iron boards are ordinary text over the picture, so they are selected,
searched, zoomed and read aloud like any other; the iron and the parchment
under them are painted to their size (`plates.js`). What is written straight on
a wall has a dark halo (`--halo` in `style.css`), without which it would run
into the bricks wherever a torch lights them.

`stage.js` runs the scenes. One draws only while it is on screen, at its own
rate, and all of them share one budget: past 30% of the main thread, everything
slows down together rather than the page sticking. `page.js` is what a scene
knows about the page it is on: where things are, where the pointer is, how big a
dot is.

**What it costs.** In a phone's window, on a processor slowed down four times,
the first draft of this page drew 5 to 10 frames a second. It draws 14 to 29 now
and shows the same, because less is done over again:

- the light of the lamps that stay where they are is worked out for four looks of
  their flames and kept (`Room`); a frame begins as a copy of one of them, and
  only the light that moves is added (`kindle`);
- a sheet of dots is shown one pixel to the dot and blown up by the browser,
  so a frame carries a ninth or a sixteenth of the pixels (`layers.js`);
- type has canvases of its own, no bigger than the part of the scene that has
  some, and what seldom changes is on one that is left alone. The map writes only
  the squares that look different now, and a monster is printed eight times a
  second, however fast the torch in front of it burns.

The tests count what every canvas is given in a frame, and allow it to cover its
scene twice.

**Reduce Motion** shows one finished frame of every scene: the doors up, the
monsters standing still, a fight told to its end as soon as he is sent in. The
buttons work, and each answers with the next finished frame.

**In one column** a button can come a whole screen after what it changes, and
whoever pressed it would see nothing happen. So the card of the chest that was
opened last, and on a phone the label of the oil, stay at the top of the window
while their buttons go by.

**Without JavaScript** the page still reads: both install commands, the results
table, every feature, all three fights, the modes and the providers are in the
HTML, and `no-script.css` lays them out and takes away the controls that would
do nothing.

## What it promises a visitor

No cookies, no analytics, no storage and no request to anybody else. The fonts
are served from the site. `website/public/_headers` holds the page to it with a
content security policy that allows the site's own files and nothing more, so
an inline script, an inline style or a tracker pasted in later doesn't run.
That is why no element carries a `style` attribute.

It opens with about 260 KB, more than half of which is typefaces. A test weighs
that as the host sends it, which is compressed, and allows 280.

## Hosting

Cloudflare Workers static assets, as the telemetry collector is on Workers
already: no server code, only `website/public/` with its `_headers`,
`_redirects` and 404 page. From `website/`:

```bash
npx wrangler deploy
```

The first deploy answers on a `workers.dev` address, which `_headers` keeps out
of search results. For the domain:

1. Buy `alterzero.dev` and add it to the same Cloudflare account.
2. Uncomment the two `[[routes]]` blocks in `website/wrangler.toml` and deploy
   again.
3. Check that `curl -fsSL https://alterzero.dev/install.sh | head -3` prints the
   top of `install.sh`, and that the page shows the short command.
4. Then put the address in the README and in the repository's About box.

A different domain is one change in `facts.js`; the tests name every other file
that has to follow.

## Working on it

```bash
cd website
npm run preview     # http://127.0.0.1:8789, with the real headers and redirects
node --test         # offline, about twenty seconds, nothing to install
```

The preview (`scripts/preview.js`) applies `_headers` and `_redirects` the way
the host does, so a policy that blocks something blocks it there first. The
tests ask the same `scripts/host.js` what a visitor would get. `npm run dev`
runs the host's own server, which needs `npm install`.

`node --test` covers the facts, the links, the headers, the weight, and the
rules of each scene. It also opens the real `index.html` on a small stand-in for
a browser (`website/testkit/`), wide and at a phone's width, presses every button
and draws every scene through its whole loop, so a scene that throws, or paints
at `NaN`, fails in CI. The stand-in has no layout engine: `testkit/visit.js` lists
where the parts of the page are in both windows, to be brought up to date when
one of them moves a long way. What the tests can't judge is how the page looks:
look at it, wide and narrow, with Reduce Motion on and off.

Two pictures are made from the page and don't follow it by themselves.
`card.png`, the one in link previews, is the top of the page: a screenshot of a
window 1440 by 756 with Reduce Motion on, without the button at its foot, which
the edge would cut through. `touch-icon.png` is Crest from `assets/crest.svg` on
the dark `#0b0a12`, 180 by 180.

## Credits

The typefaces are Jacquard 24, a blackletter that was drawn in pixels, for the
headlines; Texturina for everything there is to read; Spline Sans Mono for code
and the creatures made of it; and VT323 for the map and the bar at the foot. All
are under the SIL Open Font License, and each licence sits beside its file in
`website/public/fonts/`. They are the Latin subsets that Fontsource packages,
unchanged.
