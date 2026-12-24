# The website

**One page, a dive in pixels from a sunny surface to the seabed, that says what
Alter Zero is and hands over the install command.** It lives in `website/`, is
meant for `alterzero.dev`, and is plain files: no framework, no build step,
nothing to install, and nothing loaded from anywhere else. What is committed in
`website/public/` is what a visitor gets.

The theme is the pitch. Alter Zero takes the work nobody wants to touch, so the
page throws it in at the deep end, and everything on the way down shows one
thing about the app that is true: the ropes are the benchmark to scale, the
tether is as long as the permission mode allows, the helmet breathes through
the providers `/login` takes. A visitor who plays with it has read the page.

## The page

One body of water (`dive.js`), darker with every row from the surface to the
seabed (`water.js`), and one thing in it to a section. Crest goes down it in a
diving bell (`bell.js`): the bell hangs under the boat, keeps beside whatever is
being read, and stands on the sand at the end, its gauge at the depth of the
deepest sea. A narrow window has no margin to go down, so there it hangs under
the install command and waits at the bottom.

| Section | What it says | What there is to do | Drawn by |
| --- | --- | --- | --- |
| Throw it in at the deep end | what Alter Zero is, and the install command | pick a system, copy the command, part the shoal | `surface.js`, `shoal.js` |
| Light things float | the benchmark to scale, and the whole table | pick a measurement | `ropes.js` |
| (on the way) | something large goes by | scroll | `whale.js` |
| Clear all the way down | a real session | point at the glass, or pick a part | `porthole.js` |
| How much line will you give it? | the four permission modes | pick a mode, and see how far he goes | `tether.js` |
| Something lives down here | six features, each guarded by a mascot | find them with a light, which is on a fish | `cave.js`, `reef.js` |
| It breathes what you give it | every provider, by how you connect | swap the hose for the tank | `helmet.js` |
| Send it down alone | `alter-zero -p` and cron | send another bottle down | `bottle.js` |
| This is the bottom | the install command again, and the links | not pull the plug | `seabed.js` |

These are in `website/public/js/depths/`, and `main.js` opens them: the install
command first, since it is what a visitor came for, and a scene that can't open
doesn't close the others. While Crest is out on the tether, or hiding in the
dark, the bell has a sign up instead of him. `404.html` is the dark with nobody
in it (`lost.js`): the same light to make sure with, and a way back up.

What takes turns in one place, the two install commands and the three letters
from the bottles, is all in the HTML and holds the room of the longest, so the
page doesn't move when one takes the place of another. On a phone the commands
don't: the long one would leave a hole under the short one.

## Facts live once

The page may joke, but it may not be wrong. `website/public/js/facts.js` holds
the benchmark and the install commands, and `website/test/` reads the
repository to check the page against it:

- the benchmark, the versions and the results table are the README's;
- the install commands are the README's, word for word;
- every provider in `providers.toml` is named, by how you connect to it, and
  none that the app doesn't have;
- the permission modes are `PermissionMode`'s, `auto` marked as the default;
- the cron line names the program and the folder the way
  `docs/guides/scripting-and-ci.md` does;
- the mascots and Crest's faces are the app's own frames, from
  `src/app/mascot.rs` and `src/app/mascot_motion.rs`;
- the slash commands and keys are the ones in
  `docs/guides/commands-and-keys.md`;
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
keys to press.

## How it is drawn

Every picture but one is painted by code on a `<canvas>`, in fat pixels: a
sheet of 3 or 4 CSS pixels to the dot (`Pix` in `pixels.js`), shaded by
ordered dithering between a few inks (`pickInk`), and blown up without
smoothing. The mascots are the app's block art, drawn a quarter cell to the
dot, and the benchmark's figures are drawn too (`figures.js`), because in pixel
typefaces a 0, a 6 and an 8 look alike. The shoal, the whale and the bubbles are
typed instead, out of `><>`, `%#*` and `oO°`.

The reef is as bright as whoever the light finds in front of it, so in the cave
everybody is drawn with a dark seam (`mascot`'s `seam`), which fills their eyes
too. A test finds Crest in the finished pictures and holds every scene he is in
to that: what is round him has to be dark.

`stage.js` runs the scenes. One draws only while it is on screen, at its own
rate, and all of them share one budget: past 30% of the main thread, everything
slows down together rather than the page sticking. `page.js` is what a scene
knows about the page it is on: where things are, where the pointer is, how big a
dot is.

**Reduce Motion** shows one finished frame of every scene: the ropes let out,
the bell under its boat, the light on somebody. The buttons work, and each
answers with the next finished frame.

**Without JavaScript** the page still reads: both install commands, the results
table, the modes and the providers are in the HTML, and `no-script.css` takes
away the controls that would do nothing.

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
node --test         # offline, a couple of seconds, nothing to install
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
`assets/crest.svg` on the deep's `#04222b`, 180 by 180.

## Credits

The typefaces are B612, Handjet and Red Hat Mono, under the SIL Open Font
License; each licence sits beside its files in `website/public/fonts/`. They are
the Latin subsets that Fontsource packages, unchanged. The session behind the
porthole is a real one, and the picture in it was made by the app's own
`imagegen`.
