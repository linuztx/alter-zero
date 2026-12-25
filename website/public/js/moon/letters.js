// Little capitals, for whatever is painted on crates, screens and buttons.
// See docs/distribution/website.md *How it is drawn*.

/** Three dots wide and five tall. A digit is a row of one: 4 for its left dot, 2 for the middle one and 1 for the right one. */
export const CAPITALS = {
  A: '25755', B: '65656', C: '34443', D: '65556', E: '74647', F: '74644', G: '34553', H: '55755', I: '72227', J: '11152', K: '55655', L: '44447', M: '57755',
  N: '65555', O: '75557', P: '65644', Q: '25573', R: '65655', S: '34216', T: '72222', U: '55557', V: '55552', W: '55775', X: '55255', Y: '55222', Z: '71247',
  0: '75557', 1: '26227', 2: '61247', 3: '61216', 4: '55711', 5: '74616', 6: '34757', 7: '71222', 8: '75757', 9: '75716',
  '.': '00002', ',': '00024', '!': '22202', '?': '61202', "'": '22000', ' ': '00000',
};

const [ACROSS, DOWN] = [3, 5];

/** How many dots a line of little capitals takes, `u` dots to a dot of theirs. */
export const capsWide = (text, u = 1) => text.length * (ACROSS + 1) * u - u;

export function caps(P, text, x, y, c, u = 1) {
  [...text.toUpperCase()].forEach((letter, i) => {
    const rows = CAPITALS[letter];
    if (!rows) throw new Error(`there is no little capital "${letter}"`);
    for (let j = 0; j < DOWN; j += 1) {
      for (let k = 0; k < ACROSS; k += 1) if (rows[j] & (4 >> k)) P.rect(x + (i * (ACROSS + 1) + k) * u, y + j * u, u, u, c);
    }
  });
}

/** The same in the middle of `wide` dots from `x`. */
export const centred = (P, text, x, wide, y, c, u = 1) => caps(P, text, Math.round(x + (wide - capsWide(text, u)) / 2), y, c, u);
