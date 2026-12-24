// The install command, wherever a page hands it out: for the visitor's system,
// with a button that copies it. See docs/distribution/website.md *The install command*.
import { commandsFor } from './facts.js';
import { dial, say } from './page.js';

/** Milliseconds until a button that was pressed says "Copy" again. */
const AGAIN = 2400;

/**
 * Each place is an element with `data-install`. In it are a `code` for every
 * system and a button to pick one, all with `data-os`, and a `data-copy` button
 * with its label in a `span`. Anything else on the page that has a `data-os` is
 * for that system too.
 */
export class Install {
  /** Calls `taken` when somebody has copied a command. */
  constructor(page, taken) {
    this.page = page;
    this.taken = taken;
    this.commands = commandsFor(location.hostname);
    for (const code of page.root.querySelectorAll('[data-install] code')) say(code, this.commands[code.dataset.os]);
    this.words = [...page.root.querySelectorAll('[data-os]')].filter((element) => element.tagName !== 'BUTTON');
    this.press = dial(page.root, 'os', (os) => this.pick(os));
    this.pick(/Win/.test(navigator.platform) ? 'windows' : 'unix');
    page.root.querySelectorAll('[data-install]').forEach((place, i) => {
      place.querySelector('[data-copy]').addEventListener('click', () => this.copy(place, `copy ${i}`));
    });
  }

  /** Every place is for the same system. */
  pick(os) {
    this.os = os;
    this.press(os);
    for (const words of this.words) words.hidden = words.dataset.os !== os;
  }

  async copy(place, name) {
    const button = place.querySelector('[data-copy]');
    const label = button.querySelector('span');
    const copied = await copy(this.commands[this.os]);
    if (copied) this.taken();
    else select(place.querySelector(`code[data-os=${this.os}]`));
    say(label, copied ? 'Copied' : `Press ${/Mac/.test(navigator.platform) ? 'Cmd' : 'Ctrl'}+C`);
    button.dataset.copied = copied;
    this.page.later(name, AGAIN, () => {
      say(label, 'Copy');
      button.dataset.copied = false;
    });
  }
}

/** Whether the browser would copy `text`. It needn't: the address may not be secure, or the visitor may have said no. */
async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

function select(element) {
  const range = document.createRange();
  range.selectNodeContents(element);
  const selection = getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
}
