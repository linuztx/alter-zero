# Alter Zero website

The landing page, meant for `alterzero.dev`: a dive from the surface to the
seabed in plain HTML, CSS and JavaScript modules, with no framework, no build
step and no dependency.
[`docs/distribution/website.md`](../docs/distribution/website.md) is the design.

```
website/
├── public/                  what a visitor gets, as it is
│   ├── index.html           the page
│   ├── 404.html             the dark, with nobody in it
│   ├── style.css            how both look; no-script.css is for no JavaScript
│   ├── _headers             the security policy, and what may be cached
│   ├── _redirects           /install.sh and /install.ps1, to the scripts on main
│   ├── fonts/, img/         the typefaces with their licences, and the one screenshot
│   └── js/
│       ├── facts.js         the benchmark and the install commands
│       ├── install.js       picking a system, and copying the command
│       ├── stage.js         runs the scenes: when each draws, and how often
│       ├── page.js          what a scene knows about the page it is on
│       ├── pixels.js        fat pixels and dithering
│       ├── mascots.js       the app's own frames; figures.js draws numbers
│       ├── dive.js          where the surface is, how deep the bell hangs
│       ├── main.js          opens the sea; lost.js opens the 404 page
│       ├── paints.js        the sea's colours; dressing.js its rope and bubbles
│       └── depths/          one file to a scene, from the surface down
├── scripts/                 the preview, and the host's rules it serves by
├── testkit/                 a stand-in for a browser, for the tests
├── test/                    facts, links, headers, rules and scenes
└── wrangler.toml            what is deployed, and where
```

## Work on it

It needs only Node 20 or later, with nothing to install:

```bash
cd website
npm run preview     # http://127.0.0.1:8789, with the real headers and redirects
node --test
```

The tests hold the page to the repository: change the README's benchmark table
or install command, a provider or a permission mode, and they name what the page
has to say instead.

## Deploy

You need a Cloudflare account (the free plan is enough).

```bash
cd website
npm install
npx wrangler login
npm run deploy
```

It prints a `workers.dev` address, which stays out of search results. Attaching
the domain is in [`docs/distribution/website.md`](../docs/distribution/website.md#hosting).
