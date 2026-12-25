# The website

**One page, a ramen stall in the rain in fat pixels, that says what Alter Zero
is and hands over the install command.** It lives in `website/`, is meant for
`alterzero.dev`, and is plain files: no framework, no build step, nothing to
install, and nothing loaded from anywhere else. What is committed in
`website/public/` is what a visitor gets.

The theme is the pitch: a small kitchen serves you before the big one across the
street has found its light switch. Crest cooks at the stall, and every section
shows one thing about the app that is true: four kitchens bring the same order
as late as the agents start, their stacks of bowls are as high as what each
holds in memory, the fire is as hot as the permission mode lets him have it, the
ticket machine has a button for every provider `/login` takes. A visitor who
plays with it has read the page.

## The page

One evening, from the rain to the next morning (`main.js` opens the sections in
that order).

| Section | What it says | What there is to do | Drawn by |
| --- | --- | --- | --- |
| Served in 19 ms. | what Alter Zero is, and the install command | pick a system, copy, ring the bell until the robot across the street gives up waiting | `street.js` |
| Four kitchens, one order | the benchmark: startup, idle memory, idle CPU, CPU while typing, and the whole table | order four bowls, slowly or at real speed, pick another measurement | `kitchens.js` with `shops.js`, `chefs.js` |
| Everything on it | twelve features, one to a topping, and two toppings that are something else | take the strips off the wall, one by one or all at once, and eat it | `counter.js`, `toppings.js` |
| Three orders | what it looks like at work, in three small jobs on one repository | take a slip off the rail, and answer what the third one asks | `orders.js`, `cookery.js` |
| How hot? | the four permission modes | pick a heat, ask for each of four dishes at it, answer what he asks, and put it all back | `heat.js`, `hearth.js`, `dishes.js` |
| Many hands | subagents, and `alter-zero -p` with cron | have five folders cut up by one cook or by five helpers | `knives.js` with `board.js`, `greens.js`; `overnight.js` |
| Press for a ticket | every provider, by how you connect | press a button of the machine, and read the ticket | `tickets.js` with `vending.js`, `queue.js`, `makers.js` |
| Closing time | the install command again, the bill, how to uninstall, and the links | copy it, see what was on the bill, slurp up the noodle | `closing.js`, `morning.js` |

These are in `website/public/js/ramen/`, and share the stall and the town round
it (`stall.js`, `night.js`, `rain.js`), who is there (`folk.js`,
`strangers.js`), what words are written on (`plates.js`, `speech.js`,
`letters.js`) and what the rooms are made of (`walls.js`, `bowls.js`).
`main.js` starts the install command first, since it is what a visitor came for,
and a scene that can't open doesn't close the others. `404.html` is a page that
the raccoon has eaten (`lost.js`, `supper.js`), in front of a stall that is sold
out, with a way back.

**One noodle** runs down the whole page (`noodle.js`), out of the pot on the
first screen to whoever has its other end in the last picture. Beside each
section it hangs in the margin and swings when somebody brushes past it
(`lanes.js`). Between two sections it crosses the page, and each time somebody
has found a use for it (`crossings.js`): sparrows sit on it, the cat hunts it,
it is a skipping rope, the string of a banjo, a tug of war, the wire of the last
train and a washing line. Slurped up at the end it is gone from all of them,
until another is boiled.

**The bill** (`bill.js`) counts what a visitor has had, at 0.00 each. It lasts
as long as the page is open, and is stored nowhere.

**Who is there.** Crest and his guests are the app's mascots, and the cat and
the raccoon live in this street. A tin robot, an alien with four arms and a yeti
(`strangers.js`, and as big as cooks in `chefs.js`) were made up for this page:
they queue across the street, run the other three kitchens and sit down to the
three orders. No other agent's mark or mascot is on the page, only its name.

**The television** shows made-up jobs on the app's own screen: the wording, the
glyphs and the colours were copied from real sessions run in a terminal, down to
the two rows of the footer. A `●` in front of the agent's own words is the
colour of its text, and only a finished tool's is green, as in
`src/ui/theme.rs`. At the stove, the prompts, the answers they offer and the
refusals are the app's too, word for word. The page's test holds all of that to
the source, so a replay can't drift into an approximation. Three things differ on
purpose, because the app's own are hard to read this small: the dim grey is a
shade lighter, so are the numbers and punctuation of a changed line and two of
the colours in what changed, and the ground under that is a shade darker.

## Facts live once

The page may joke, but it may not be wrong. `website/public/js/facts.js` holds
the benchmark and the install commands, and `website/test/` reads the
repository to check the page against it:

- the benchmark, the versions and the results table are the README's, and the
  machine they were measured on is the one in `docs/performance/startup.md`;
- the install commands are the README's, word for word, and how to uninstall is
  what `docs/guides/installation.md` says;
- the ticket machine has a button for every provider in `providers.toml`, in the
  row for how you connect to it, and none for one the app doesn't have;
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
art, drawn a quarter cell to the dot. Lamplight and neon are a `halo`
(`night.js`): more and more of the dots round a lamp take its colour. A wet
street is what stands on it, painted a second time upside down and running
(`reflect` in `rain.js`). Steam is made of characters, and so are the vegetables
on the boards, which are drawn out of their folder's code.

Crest's blue is close to half of what is behind him here, from the night sky to
a tiled wall, so he would be lost on it. He is drawn with a dark seam wherever he
turns up (`mascot`'s `seam`), which fills his eyes too. A test finds him in the
finished pictures: what is round him has to be dark.

**Words** stay words. The headlines, the strips on the wall, the slips and the
buttons of the machine are ordinary text over the picture, so they are selected,
searched, zoomed and read aloud like any other; the wood and the paper under
them are painted to their size (`plates.js`). What is written straight on a wall
has a dark halo (`--halo` in `style.css`), without which it would run into the
bricks. Only signs that belong to the picture are painted: a row of lamps, and
the four kana that say ramen, which are typed as dots (`letters.js`) so that no
Japanese typeface has to be sent for them.

`stage.js` runs the scenes. One draws only while it is on screen, at its own
rate, and all of them share one budget: past 30% of the main thread, everything
slows down together rather than the page sticking. It fetches the typefaces too,
because a browser does that by itself only for text on the page and not for what
is written on a canvas. `page.js` is what a scene knows about the page it is on:
where things are, where the pointer is, how big a dot is.

**What it costs.** In a phone's window, on a processor slowed down four times,
the browser gets through 58 to 61 frames a second anywhere on the page, and the
first scene is there after 0.4 seconds. Three things keep it there:

- a scene plays at 10 to 20 frames a second, as a cartoon does, and what doesn't
  move in it is painted once and copied (`kept` in `page.js`), or is a painting
  of its own that nobody asks for again (`painting` in `layers.js`);
- a sheet of dots is shown one pixel to the dot and blown up by the browser,
  so a frame carries a ninth or a sixteenth of the pixels (`layers.js`);
- type has canvases of its own, no bigger than the part of the scene that has
  some, and what seldom changes is on one that is left alone.

The tests count what every canvas is given in a frame, and allow it to cover its
scene twice.

**Reduce Motion** shows one finished frame of every scene: the bowls on the
counter, an order cooked, the noodle hanging still. The buttons work, and each
answers with the next finished frame.

**In one column** a button can come a whole screen after what it changes, and
whoever pressed it would see nothing happen. So on a phone the ticket stays at
the top of the window while the buttons of the machine go by.

**Without JavaScript** the page still reads: both install commands, the results
table, every topping, all three orders, the four heats and the providers are in
the HTML, and `no-script.css` lays them out and takes away the controls that
would do nothing.

## What it promises a visitor

No cookies, no analytics, no storage and no request to anybody else. The fonts
are served from the site. `website/public/_headers` holds the page to it with a
content security policy that allows the site's own files and nothing more, so
an inline script, an inline style or a tracker pasted in later doesn't run.
That is why no element carries a `style` attribute.

It opens with about 230 KB, two fifths of which is typefaces. A test weighs that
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
`card.png`, the one in link previews, is the top of the page in a window 1440 by
756, on a frame with rain in it, without the install board and the bell, which
would be too small to read there. `touch-icon.png` is Crest from
`assets/crest.svg` on the dark `#0c0b22`, 180 by 180.

## Credits

The typefaces are Dela Gothic One, which is as fat as a shop sign, for the
headlines; Zen Maru Gothic for everything there is to read; Yusei Magic for what
is written with a brush pen, on the slips and the strips; M PLUS 1 Code for code
and the app's screen; and DotGothic16 for signs made of lamps. All are under the
SIL Open Font License, and each licence sits beside its file in
`website/public/fonts/`. They are the Latin subsets that Fontsource packages,
unchanged.
