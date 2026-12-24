# The website

**One page, a campsite in fat pixels, that says what Alter Zero is and hands
over the install command.** It lives in `website/`, is meant for
`alterzero.dev`, and is plain files: no framework, no build step, nothing to
install, and nothing loaded from anywhere else. What is committed in
`website/public/` is what a visitor gets.

The theme is the pitch: pack light. Crest carries what he owns in a hankie on a
stick while the others come up the hill behind mules, and every scene shows one
thing about the app that is true: the mules' loads are idle memory to scale, the
tents go up as fast as the agents start, the campfire is the permission mode,
the stove burns the providers `/login` takes. A visitor who plays with it has
read the page.

## The page

One scene to a section, from a bright afternoon at the top, through the night,
to the morning after (`main.js` opens them in that order). Between two scenes
the ground is cut open (`trail.js`): treetops, soil, a path across and a finger
post, and Crest hikes it as the page is read, one way and then the other, so
that he is always on his way to what comes next.

| Section | What it says | What there is to do | Drawn by |
| --- | --- | --- | --- |
| Pack light. | what Alter Zero is, and the install command | pick a system, copy, blow everybody's bundles away | `hill.js`, `cliff.js`, `mules.js` |
| Four campers, one hill | the benchmark: startup, idle memory, idle CPU, CPU while typing, and the whole table | pick a measurement, blow the whistle, see it at real speed | `pitches.js` |
| What he packed | twelve features, one to a thing in his bag, and two things that aren't | pick things up, pack it all and weigh it | `bag.js`, `things.js` |
| Tell us a scary one | what it looks like at work, in three stories | pick a story, snap a twig | `tent.js`, `shadows.js` |
| Who holds the matches? | the four permission modes | pick a mode, toast a marshmallow on its fire | `fire.js`, `blaze.js` |
| What the trail camera saw | `alter-zero -p` and cron | look through the night's pictures | `camera.js`, `shots.js` |
| Bring your own gas | every provider, by how you connect | put one under the coffee pot | `stove.js`, `kitchen.js` |
| Site 5 is free | the install command again, how to uninstall, and the links | copy it to be in the picture, then take the picture | `photo.js`, `crew.js` |

These are in `website/public/js/camp/`, and share what grows there
(`nature.js`), what campers bring (`props.js`), the signs (`signs.js`) and the
sparks that fly when a command is copied (`sparks.js`). `main.js` starts the
install command first, since it is what a visitor came for, and a scene that
can't open doesn't close the others. `404.html` is the raccoon with what is left
of the page (`lost.js`), and a way back.

**The stories** are made up, but the screen that tells them is the app's own:
the wording, the glyphs and the colours were copied from a real session run in a
terminal, down to the two rows of the footer. A `●` in front of the agent's own
words is the colour of its text, and only a finished tool's is green, as in
`src/ui/theme.rs`. The page's test holds the screen's colours to the app's
palette (`src/ui/palette.rs`), so a replay can't drift into an approximation.
Three things differ on purpose, because the app's own are hard to read this
small: the dim grey is a shade lighter, so are the numbers and punctuation of a
changed line, and the ground under the characters that changed is a shade darker.

## Facts live once

The page may joke, but it may not be wrong. `website/public/js/facts.js` holds
the benchmark and the install commands, and `website/test/` reads the
repository to check the page against it:

- the benchmark, the versions and the results table are the README's;
- the install commands are the README's, word for word;
- there is gas for every provider in `providers.toml`, and none for one the app
  doesn't have;
- the permission modes are `PermissionMode`'s, `auto` marked as the default;
- the cron example is the one in `docs/guides/scripting-and-ci.md`;
- the mascots, their blinks and Crest's steps are the app's own frames, from
  `src/app/mascot.rs` and `src/app/mascot_motion.rs`;
- the stories' screen has the app's colours and glyphs, bullet for bullet;
- every link into the repository names a file that is there.

So a change to any of those fails `node --test` in `website/` until the page
says the same. The page never names the app's current version, which only a
release changes; it names the version that was measured.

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
between a few inks (`pickInk`), and blown up without smoothing. Sprites are
typed as rows of letters, and each letter is one of the page's inks
(`paints.js`). The mascots are the app's block art, drawn a quarter cell to the
dot. Clouds, steam, sparks and the big fire are made of type instead, a
character to the cell, as a terminal would draw them.

The headline is the page's real `<h1>`. `cliff.js` cuts its letters out of
rock wherever the browser put them, so it is selected, searched, zoomed and read
aloud like any other heading; without JavaScript it is plain type.

Crest's blue is close to the sky and to the snow, so on either he would be lost.
He is drawn with a dark seam wherever he turns up (`mascot`'s `seam`), which
fills his eyes too. A test finds him in the finished pictures: what is round
him has to be dark.

The visitor's place in the group photo is kept by a board cut to their shape,
as solid as everybody else and with "you" on it in the same fat pixels. It was
a see-through weave with the word in smooth type, which looked like a picture
that hadn't loaded.

`stage.js` runs the scenes. One draws only while it is on screen, at its own
rate, and all of them share one budget: past 30% of the main thread, everything
slows down together rather than the page sticking. `page.js` is what a scene
knows about the page it is on: where things are, where the pointer is, how big a
dot is.

What has a beginning waits until it can be seen: the first race and the first
story start when their picture comes up into the window, not when the page
opens. A story then goes on for as long as any of its section is on screen,
because on a phone it is read when the tent above it has gone by.

What costs most is not the painting but laying a sheet on the canvas, which the
browser copies pixel by pixel on a machine that draws without a graphics card.
So a scene paints what stands still once and keeps it, begins every frame's sheet
as a copy of that (`Pix.copy`), and lays the one sheet; a second layer is for
what must lie over type. The tests count the layers of every frame and allow two.
Laid in five, the top of the page copied four times as many pixels, and in a
browser slowed down four times it drew 11 frames a second instead of 43.

**Reduce Motion** shows one finished frame of every scene: the tents up, the bag
laid out, the story told to its end. The buttons work, and each answers with the
next finished frame.

**In one column**, in a window under 1240 px, a button can come a whole screen
after the picture it changes, and whoever pressed it would see nothing happen.
So the label that says what a thing is, and the fire, stay at the top of the
window while their buttons go by, and the twig lies right under the tent. A
window under 540 px high, such as a phone held sideways, has no room to spare
for that, and there they scroll away like the rest.

**Without JavaScript** the page still reads: both install commands, the results
table, every feature, all three stories, the modes and the providers are in the
HTML, and `no-script.css` lays them out and takes away the controls that would
do nothing.

## What it promises a visitor

No cookies, no analytics, no storage and no request to anybody else. The fonts
are served from the site. `website/public/_headers` holds the page to it with a
content security policy that allows the site's own files and nothing more, so
an inline script, an inline style or a tracker pasted in later doesn't run.
That is why no element carries a `style` attribute.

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
node --test         # offline, about ten seconds, nothing to install
```

The preview (`scripts/preview.js`) applies `_headers` and `_redirects` the way
the host does, so a policy that blocks something blocks it there first. The
tests ask the same `scripts/host.js` what a visitor would get. `npm run dev`
runs the host's own server, which needs `npm install`.

`node --test` covers the facts, the links, the headers, the weight, and the
rules of each scene. It also opens the real `index.html` on a small stand-in for
a browser (`website/testkit/`), presses every button and draws every scene
through its whole loop, so a scene that throws, or paints at `NaN`, fails in CI.
What it can't judge is how the page looks: look at it, wide and at phone width,
with Reduce Motion on and off.

Two pictures are made from the page and don't follow it by themselves.
`card.png`, the one in link previews, is the top of the page: a screenshot of a
window 1440 by 756 with Reduce Motion on. `touch-icon.png` is Crest from
`assets/crest.svg` on the pines' `#143f36`, 180 by 180.

## Credits

The typefaces are National Park, drawn after the routed wooden signs of the
United States' national parks, and Intel One Mono, both under the SIL Open Font
License; each licence sits beside its file in `website/public/fonts/`. They are
the variable Latin subsets that Fontsource packages, unchanged.
