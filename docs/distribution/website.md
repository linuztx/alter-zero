# The website

**One page, a Moon landing in fat pixels, that says what Alter Zero is and hands
over the install command.** It lives in `website/`, is meant for
`alterzero.dev`, and is plain files: no framework, no build step, nothing to
install, and nothing loaded from anywhere else. What is committed in
`website/public/` is what a visitor gets.

The theme is the pitch: he has landed in a tin can while the rocket beside his
is still being loaded. Every section shows one thing about the app that is true:
four rockets leave as late as the agents start and are as tall as what each
holds in memory, the ship has a room for every feature, his rope is as long as
the permission mode lets it be, the radio has a station for every provider
`/login` takes. A visitor who plays with it has read the page.

## The page

One flight, from the landing to the splash (`main.js` opens the sections in that
order).

| Section | What it says | What there is to do | Drawn by |
| --- | --- | --- | --- |
| One small binary. | what Alter Zero is, and the install command | pick a system, copy, have him jump or walk, turn the Earth, and be curious about the robot and about one of the rocks | `landing.js` with `site.js`, `yard.js`, `legs.js`, `earth.js`, `stevedore.js`, `rock.js` |
| Four rockets, one button | the benchmark: startup, idle memory, idle CPU, CPU while typing, and the whole table | launch all four, slowly or at real speed, pick another measurement, and type something | `pads.js` with `rockets.js`, `plain.js` |
| The whole ship, cut in half | twelve features, one to a room, and two rooms that are something else | point at a room, and the light goes on | `ship.js`, `rooms.js` with `upstairs.js`, `downstairs.js`, `hull.js` |
| Houston, we have a problem | what it looks like at work, in three small jobs on one repository | send a problem up to him and watch the screen | `houston.js` with `control.js`, `monitors.js`, `crew.js`, `clocks.js` |
| How long is his rope? | the four permission modes | pick a rope, send him to each of four things, answer what he asks, and put it all back | `rope.js` with `errands.js`, `tether.js`, `cord.js`, `hole.js` |
| The far side | subagents, and `alter-zero -p` with cron | look for eight places with a lamp of your own, or send one of them or four | `farside.js` with `rounds.js`, `orb.js`, `finds.js`, `neighbour.js` |
| Sixteen stations | every provider, by how you connect | turn the dial, or press a key | `radio.js` with `receiver.js`, `needle.js`, `stations.js` |
| Splashdown | the install command again, what was done up there, how to uninstall, and the links | copy it, and read what is on the patch | `splash.js` with `descent.js`, `water.js`, `afloat.js`, `morning.js`, `patch.js` |

These are in `website/public/js/moon/`, and share the ground, the sky and the
light (`ground.js`), what everybody wears outside (`suits.js`), what somebody
says out loud (`speech.js`), what words are written on (`plates.js`,
`letters.js`) and whatever is so near that its corners are rounded (`near.js`).
`main.js` starts the install command first, since it is what a visitor came for,
and a scene that can't open doesn't close the others. `404.html` is a page that
has come loose and drifts away, with Crest after it on a rope that is a little
too short (`lost.js`, `drift.js`), and a way back.

**One long leap.** Three times the ground is sawn through, and there is a gap of
black space before the next piece (`leaps.js`). He leaps over it as the page is
scrolled, past something that people left up here: a golf ball, a cow and a
pizza (`oddities.js`).

**How far it is to go home** is on a sign in the corner while somebody scrolls
(`away.js`): 384,400 km from the ground, a little less out on his rope, and a
good deal more behind the Moon. At the end of the page it runs down with him as
he falls.

**The mission** (`mission.js`) counts what a visitor has done: footprints,
problems, rooms, home folders and one sock. It is read out after the splash and
sewn onto a patch. It lasts as long as the page is open, and is stored nowhere.

**Who is there.** Crest and the five others in glass helmets are the app's
mascots. The robot that loads the other rocket, and the shy one with three feet
and two socks who has always lived there, were made up for this page
(`robot.js`, `local.js`). The other three rockets are drawn alike, so that only
what is measured differs. No other agent's mark or mascot is on the page, only
its name.

**The big screen** in Houston shows made-up jobs on the app's own screen: the
wording, the glyphs and the colours were copied from real sessions run in a
terminal, down to the two rows of the footer. A `●` in front of the agent's own
words is the colour of its text, and only a finished tool's is green, as in
`src/ui/theme.rs`. Beside the rope, the prompts, the answers they offer and the
refusals are the app's too, word for word. The page's test holds all of that to
the source, so a replay can't drift into an approximation. Three things differ on
purpose, because the app's own are hard to read this small: the dim grey is a
shade lighter, so are the numbers, the punctuation and a function's new name in a
changed line, and the ground under the characters that changed is a shade darker.

## Facts live once

The page may joke, but it may not be wrong. `website/public/js/facts.js` holds
the benchmark and the install commands, and `website/test/` reads the
repository to check the page against it:

- the benchmark, the versions and the results table are the README's, and the
  machine they were measured on is the one in `docs/performance/startup.md`;
- the install commands are the README's, word for word, and how to uninstall is
  what `docs/guides/installation.md` says;
- the radio has a station for every provider in `providers.toml`, in the group
  for how you connect to it, and none for one the app doesn't have;
- the permission modes are `PermissionMode`'s, `auto` marked as the default;
- the cron example is the one in `docs/guides/scripting-and-ci.md`, and the
  slash commands and keys are in `docs/guides/commands-and-keys.md`;
- the mascots and Crest's faces are the app's own frames, from
  `src/app/mascot.rs` and `src/app/mascot_motion.rs`;
- the screens have the app's words, colours and glyphs, bullet for bullet, and a
  diff adds up to what its header says;
- every link into the repository names a file that is there.

So a change to any of those fails `node --test` in `website/` until the page
says the same. The benchmark names the version that was measured, and no test
asks for a newer one: otherwise every release would have to wait for the website.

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
art, drawn a quarter cell to the dot.

The light is the Moon's. The sun is low on the left and there is no air, so a
shadow is one dark shape with an edge (`shadow` in `ground.js`), and whatever
stands on the dust throws one to the right. Only the last picture has air, and
with it a sky of more than one colour. Some things turn out to be made of
characters: the Earth, which is a thousand of them on a ball (`earth.js`), the
ground of the far side, which is code wherever a light has been over it
(`orb.js`), and a station's name on the radio, in which every dot of a capital is
a letter of that name (`sign` in `stations.js`).

Crest's blue would be lost on pale dust. Outside he wears a bubble of dark glass,
and everywhere he is drawn with a dark seam (`mascot`'s `seam`), which fills his
eyes too. A test finds him in the finished pictures: what is round him has to be
dark.

**Words** stay words. The headlines, the names on the pads and the rooms and the
keys of the radio are ordinary text over the picture, so they are selected,
searched, zoomed and read aloud like any other; the enamel and the paper under
them are painted to their size (`plates.js`). The stars keep away from what is
written on the sky, and so does whatever moves: where a window has no room
beside the last headline, he falls from behind the install command and not
across the words (`comesFrom` in `descent.js`). Only what belongs to the picture
is painted: a loading bar, the monitors in Houston, the labels on crates
(`letters.js`), what somebody says out loud, and the places on the far side when
a light falls on them. Those places are in a list beside it too.

`stage.js` runs the scenes. One draws only while it is on screen, at its own
rate, and all of them share one budget: past 30% of the main thread, everything
slows down together rather than the page sticking. It fetches the typefaces too,
because a browser does that by itself only for text on the page and not for what
is written on a canvas. `page.js` is what a scene knows about the page it is on:
where things are, where the pointer is, how big a dot is.

**What it costs.** In a phone's window, on a processor slowed down four times,
the browser gets through 58 to 61 frames a second anywhere on the page, and the
first scene is there after 0.3 to 0.4 seconds. Three things keep it there:

- a scene plays at 10 to 20 frames a second, as a cartoon does, and what doesn't
  move in it is painted once and copied (`kept` in `page.js`), or is a painting
  of its own that nobody asks for again (`painting` in `layers.js`);
- a sheet of dots is shown one pixel to the dot and blown up by the browser,
  so a frame carries a ninth or a sixteenth of the pixels (`layers.js`);
- type has canvases of its own, no bigger than the part of the scene that has
  some, and what seldom changes is on one that is left alone.

The tests count what every canvas is given in a frame, and allow it to cover its
scene twice.

**Reduce Motion** shows one finished frame of every scene: he stands beside his
lander, his rope is taut, the capsule floats. The buttons work, and each answers
with the next finished frame.

**In one column** a button can come a whole screen after what it changes, and
whoever pressed it would see nothing happen. So on a phone the rockets stand
over their buttons, and in every narrow window what a room is for stays at the
top while the ship goes by under it.

**Without JavaScript** the page still reads: both install commands, the results
table, every room, all three jobs, the four ropes, the eight places and the
providers are in the HTML, and `no-script.css` lays them out and takes away the
controls that would do nothing.

## What it promises a visitor

No cookies, no analytics, no storage and no request to anybody else. The fonts
are served from the site. `website/public/_headers` holds the page to it with a
content security policy that allows the site's own files and nothing more, so
an inline script, an inline style or a tracker pasted in later doesn't run.
That is why no element carries a `style` attribute.

It opens with about 240 KB, a third of which is typefaces. A test weighs that
as the host sends it, which is compressed, and allows 280.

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
node --test         # offline, about fifteen seconds, nothing to install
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
`card.png`, the one in link previews, is the first screen of a window 1920 by
1008, taken at three quarters of its size, so that every dot is three pixels. It
is taken under the name `alterzero.dev`, which shows the short command, and
without the sign in the corner. `touch-icon.png` is Crest from
`assets/crest.svg` on the dark `#05050c`, 180 by 180.

## Credits

The typefaces are Anybody, in two of its wide and heavy cuts, for the headlines;
Jost, a relative of the Futura on the plaque that Apollo 11 left up there, for
everything there is to read; Martian Mono for code and the app's screen; and
Handjet, whose strokes are rows of dots, for the signs. All are under the SIL Open
Font License, and each licence sits beside its file in `website/public/fonts/`.
They are the Latin subsets that Fontsource packages, cut down to the widths and
weights the page uses.
