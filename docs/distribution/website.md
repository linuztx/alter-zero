# The website

**One page, a pixel funfair, that says what Alter Zero is and hands over the
install command.** It lives in `website/`, is meant for `alterzero.dev`, and is
plain files: no framework, no build step, nothing to install, and nothing
loaded from anywhere else. What is committed in `website/public/` is what a
visitor gets.

The theme is the pitch. Admission is zero, the mascots run the stalls, and
every attraction shows one thing about the app that is true: the race is the
startup benchmark to scale, the rides are the permission modes, the coin booth
takes the providers `/login` takes. A visitor who plays with it has read the
page.

## The page

One section to an attraction, from sunset at the gate to lights out at the
bottom (`sky.js`). On a wide window a helter-skelter runs down the right margin
and Crest comes down it in a rubber duck, beside whatever is being read
(`slide.js`, `duck.js`). He stops once to a turn, in front of the tower: there
the whole duck is on the page, and nothing is behind his face but the stripes.

| Section | What it says | What there is to do | Drawn by |
| --- | --- | --- | --- |
| The gate | what Alter Zero is, and the install command | pick a system, tear off the copy stub, spin the wheel | `gate.js` |
| The 19 millisecond derby | startup, to scale | run it again, or at real speed | `derby.js` |
| Lowest score wins | idle memory, idle CPU, CPU while typing, and the whole table | pick a measurement | `striker.js` |
| Now showing | a real session | pick a reel, stand in front of the projector | `show.js` |
| Whack a bug | it fixes causes, not symptoms | whack them, or send Alter Zero down | `bugs.js` |
| You must trust it this much to ride | the four permission modes | pick a mode, watch its ride | `rides.js`, `rides/` |
| It runs on your tokens | every provider, by how you connect | drop a coin in | `tokens.js` |
| After closing | `alter-zero -p` and cron | hold still, or he stops sweeping | `night.js` |
| Take one home | the install command again, and the links | work the claw machine | `claw.js` |

These are in `website/public/js/stalls/`, and `main.js` opens them: the install
command first, since it is what a visitor came for, and a stall that can't open
doesn't close the others. `404.html` is the fair after closing (`closed.js`):
the same night scene, and a way back.

## Facts live once

The page may joke, but it may not be wrong. `website/public/js/facts.js` holds
the benchmark and the install commands, and `website/test/` reads the
repository to check the page against it:

- the benchmark, the versions and the results table are the README's;
- the install commands are the README's, word for word;
- there is a coin for every provider in `providers.toml`, and none for one the
  app doesn't have;
- the permission modes are `PermissionMode`'s, `auto` marked as the default;
- the cron example is the one in `docs/guides/scripting-and-ci.md`;
- the mascots and Crest's faces are the app's own frames, from
  `src/app/mascot.rs` and `src/app/mascot_motion.rs`;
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
typefaces a 0, a 6 and an 8 look alike.

Crest's blue is as bright as the sunset behind the slide and close to the cream
of the tower's stripes, so on either he would be lost. He is drawn with a dark
seam wherever he turns up (`mascot`'s `seam`), which fills his eyes too, and the
duck is dark inside. A test finds him in the finished pictures and holds every
scene to the claw machine: what is round him has to be dark.

`stage.js` runs the scenes. One draws only while it is on screen, at its own
rate, and all of them share one budget: past 30% of the main thread, everything
slows down together rather than the page sticking. `page.js` is what a scene
knows about the page it is on: where things are, where the pointer is, how big a
dot is.

**Reduce Motion** shows one finished frame of every scene: the race run, the
pucks at the top of their climb, the wheel still. The buttons work, and each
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
rules of each game. It also opens the real `index.html` on a small stand-in for
a browser (`website/testkit/`), presses every button and draws every scene
through its whole loop, so a scene that throws, or paints at `NaN`, fails in CI.
What it can't judge is how the page looks: look at it, wide and at phone width,
with Reduce Motion on and off.

Two pictures are made from the page and don't follow it by themselves.
`card.png`, the one in link previews, is the top of the page: a screenshot of a
window 1440 by 756 with Reduce Motion on. `touch-icon.png` is Crest from
`assets/crest.svg` on the night sky's `#2d1030`, 180 by 180.

## Credits

The typefaces are Bitcount Prop Double, Sometype Mono and Zilla Slab, under the
SIL Open Font License; each licence sits beside its files in
`website/public/fonts/`. They are the Latin subsets that Fontsource packages.
The session on the cinema screen is a real one, and the picture in it was made
by the app's own `imagegen`.

Zilla Slab is changed in one way. It offers its lining and tabular figures only
to text with a Latin letter in it, so Safari drew old-style figures in a cell
that is only a number. fontTools gives them to every script:

```python
from fontTools.ttLib import TTFont

font = TTFont("zilla-slab-latin-500-normal.woff2")  # and 600, and 700
scripts = {r.ScriptTag: r.Script for r in font["GSUB"].table.ScriptList.ScriptRecord}
scripts["DFLT"].DefaultLangSys = scripts["latn"].DefaultLangSys
font.save("zilla-slab-500.woff2")
```
