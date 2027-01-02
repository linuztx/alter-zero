// The form an announcement is written and edited with
// (docs/distribution/announcements.md *Writing one*). What it takes is
// `announcements.readDraft`'s to say; this puts it back with what was wrong.
import { ANSWER_TEXT_MAX, BODY_MAX, OPTIONS_MAX, SYSTEMS, TITLE_MAX } from './announcements.js';
import { html, raw } from './html.js';
import { panel, renderPage } from './page.js';

const KINDS = [
  ['note', 'Note', 'Says something'],
  ['yes_no', 'Yes or no', 'They press y or n'],
  ['poll', 'Poll', 'They pick from a list'],
  ['text', 'Reply', 'They write back'],
];
const SYSTEM_NAMES = { linux: 'Linux', macos: 'macOS', windows: 'Windows' };

const flag = (name, on) => on && raw(` ${name}`);

/**
 * `id` is the announcement being edited, if one is, and `locked` whether its
 * question has been answered and so can't change.
 */
export function renderForm({ values, errors, id, locked, today, nonce }) {
  const said = (name) => errors[name] && html` aria-invalid="true" aria-describedby="${name}-error"`;
  const wrong = (name) => errors[name] && html`<span class="wrong" id="${name}-error">${errors[name]}</span>`;
  const counter = (name, max, lines) => html`<span data-count="${name}" data-max="${max}"${lines && raw(' data-lines=""')}></span>`;
  const words = (name, label, { max, rows, hint = '', lines, fixed, type = 'text', more } = {}) => html`<div class="field"><label class="label" for="${name}">${label}${max && counter(name, max, lines)}</label>${
    rows
      ? html`<textarea class="input" id="${name}" name="${name}" rows="${rows}" placeholder="${hint}"${said(name)}${flag('disabled', fixed)}>\n${values[name]}</textarea>`
      : html`<input class="input" type="${type}" id="${name}" name="${name}" value="${values[name]}" placeholder="${hint}" autocomplete="off"${more}${said(name)}>`}${wrong(name)}</div>`;
  const tick = (name, label) => html`<label class="option"><input type="checkbox" name="${name}"${flag('checked', values[name])}${flag('disabled', locked)}> ${label}</label>`;
  const count = Object.keys(errors).length;
  const title = id ? 'Edit announcement' : 'New announcement';

  const kind = html`<fieldset class="field"><legend class="label">What is it?</legend><div class="kinds">${
    KINDS.map(([value, name, does]) => html`<label class="kind"><input type="radio" name="kind" value="${value}"${flag('checked', (values.kind || 'note') === value)}${flag('disabled', locked)}><b>${name}</b><span>${does}</span></label>`)
  }</div>${wrong('kind')}${locked && html`<p class="note">People have answered this, so what it asks can't change</p>`}</fieldset>`;

  const question = html`<div class="for-poll">${words('options', 'Answers, one on each line', { max: OPTIONS_MAX, lines: true, rows: 4, hint: 'Voice input\nVim keys\nShared sessions', fixed: locked })}
${tick('multiple', 'They can pick more than one')}${tick('other', 'Add “Something else”, answered in their own words')}</div>
<div class="for-comment">${tick('comment', 'They can add a few words of their own')}</div>`;

  const who = html`<fieldset class="field"><legend class="label">Who sees it?<span>none ticked is everyone</span></legend><div class="inline">${
    SYSTEMS.map((system) => html`<label class="option"><input type="checkbox" name="systems" value="${system}"${flag('checked', values.systems.includes(system))}> ${SYSTEM_NAMES[system]}</label>`)}</div>${wrong('systems')}</fieldset>
<div class="pair">${words('min_version', 'First version', { hint: 'any' })}${words('max_version', 'Last version', { hint: 'any' })}${
    words('closes_on', 'Last day', { type: 'date', more: html` min="${today}"` })}</div>`;

  return renderPage({
    title, here: 'announcements', nonce, signedIn: true,
    body: html`<div class="heading"><div><h1><span class="title">${title}</span></h1>${
      count > 0 && html`<p class="bad" role="alert">Not ${id ? 'saved' : 'published'} yet: ${count === 1 ? 'one thing' : `${count} things`} to fix below</p>`}</div></div>
<div class="compose"><form method="post" action="/announcements${id && `/${id}`}" data-compose="" novalidate>
${kind}
${words('title', 'Title', { max: TITLE_MAX, hint: 'What should we build next?' })}
${words('body', 'More about it', { max: BODY_MAX, rows: 4, hint: 'Optional' })}
${words('link', 'Link', { hint: 'https://' })}
${question}
${who}
<div class="actions field"><button type="submit" class="button main">${id ? 'Save' : 'Publish'}</button><a class="button" href="/announcements${id && `/${id}`}">Cancel</a></div>
<p class="note">${id ? 'The change reaches each install when it next checks, within a day' : 'It is live at once, and each install shows it when it next checks, within a day'}. A reply holds up to ${ANSWER_TEXT_MAX.toLocaleString('en-US')} characters</p>
</form>
<div class="beside js-only">${panel({ title: 'In the terminal', body: html`<div class="term" data-preview=""></div>` })}</div></div>`,
  });
}
