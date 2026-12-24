// The 404 page: the fair after closing, with nobody there but him.
// See docs/distribution/website.md *The page*.
import { Page } from './page.js';
import { Stage } from './stage.js';
import { Night } from './stalls/night.js';
import { Sky } from './stalls/sky.js';

const page = new Page(document.querySelector('.fair'), new Stage());
new Sky(page, page.root.querySelector('.sky'));
new Night(page, page.root);
