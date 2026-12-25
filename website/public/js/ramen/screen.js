// The app's own screen, wherever the page shows it. See
// docs/distribution/website.md *The page*.

/** A terminal scrolls by whole lines: what no longer fits goes from the top, and the banner goes first. */
export function tidy(screen) {
  const roll = screen.querySelector('.roll');
  const lines = [...roll.querySelectorAll('.hello, .tale[data-on=true] .ln')];
  for (const line of lines) line.hidden = false;
  for (const line of lines) {
    if (roll.offsetHeight <= screen.clientHeight) return;
    line.hidden = true;
  }
}
