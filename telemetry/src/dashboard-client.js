// These scripts contain application code only. Dashboard values are supplied
// through escaped HTML attributes and read as text, never embedded in JavaScript.
// See docs/distribution/telemetry.md *The dashboard*.
/** The themes the picker offers, in its order: the scenes, then the palettes of the app's own `/theme`. */
export const THEME_NAMES = ['system', 'aurora', 'ridge', 'tide', 'atlas', 'mocha', 'macchiato', 'frappe', 'latte', 'nord', 'dracula'];
/** The one a page opens on until its reader picks another. */
export const DEFAULT_THEME = 'atlas';
const THEME_LIST = `[${THEME_NAMES.map((name) => `'${name}'`).join(', ')}]`;

export const DASHBOARD_BOOT = String.raw`
(() => {
  const themes = ${THEME_LIST};
  let theme = '${DEFAULT_THEME}';
  try {
    const saved = localStorage.getItem('alter-zero-telemetry-theme');
    if (themes.includes(saved)) theme = saved;
  } catch {}
  document.documentElement.dataset.theme = theme;
})();
`;

export const DASHBOARD_SCRIPT = String.raw`
(() => {
  const root = document.documentElement;
  const themes = ${THEME_LIST};
  const number = new Intl.NumberFormat();
  const date = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
  const count = (value) => {
    const parsed = Number(value);
    return Number.isFinite(parsed) && parsed >= 0 ? parsed : 0;
  };
  const themePicker = document.getElementById('theme-picker');
  if (themePicker) {
    themePicker.value = themes.includes(root.dataset.theme) ? root.dataset.theme : '${DEFAULT_THEME}';
    themePicker.addEventListener('change', () => {
      const theme = themes.includes(themePicker.value) ? themePicker.value : '${DEFAULT_THEME}';
      root.dataset.theme = theme;
      themePicker.value = theme;
      try { localStorage.setItem('alter-zero-telemetry-theme', theme); } catch {}
    });
  }

  const refresh = document.getElementById('refresh-dashboard');
  if (refresh) refresh.addEventListener('click', () => location.reload());

  const chart = document.getElementById('activity-chart');
  if (chart) {
    const readout = document.getElementById('chart-readout');
    const points = Array.from(chart.querySelectorAll('ol.bars > li[data-day]'))
      .map((item) => ({ item, button: item.querySelector('button.chart-hit') }))
      .filter((point) => point.button);
    let activeIndex = points.length - 1;
    const inspect = (index) => {
      if (!points[index]) return;
      activeIndex = index;
      points.forEach((point, i) => {
        point.button.tabIndex = i === index ? 0 : -1;
        point.item.classList.toggle('is-active', i === index);
      });
      if (readout) {
        const data = points[index].item.dataset;
        const day = new Date(data.day + 'T00:00:00Z');
        const label = Number.isNaN(day.getTime()) ? data.day : date.format(day);
        readout.textContent = label + ' · ' + number.format(count(data.users)) + ' active · ' + number.format(count(data.new)) + ' new';
      }
    };
    points.forEach((point, index) => {
      point.button.addEventListener('focus', () => inspect(index));
      point.button.addEventListener('mouseenter', () => inspect(index));
      point.button.addEventListener('click', () => inspect(index));
      point.button.addEventListener('keydown', (event) => {
        let next = activeIndex;
        if (event.key === 'ArrowLeft') next = Math.max(0, index - 1);
        else if (event.key === 'ArrowRight') next = Math.min(points.length - 1, index + 1);
        else if (event.key === 'Home') next = 0;
        else if (event.key === 'End') next = points.length - 1;
        else return;
        event.preventDefault();
        inspect(next);
        points[next].button.focus();
      });
    });
    inspect(activeIndex);

    const views = Array.from(document.querySelectorAll('button[data-chart-view]'));
    const setView = (view) => {
      if (view !== 'bars' && view !== 'line') return;
      chart.dataset.view = view;
      views.forEach((button) => button.setAttribute('aria-pressed', String(button.dataset.chartView === view)));
    };
    views.forEach((button) => button.addEventListener('click', () => setView(button.dataset.chartView)));
    setView(chart.dataset.view === 'line' ? 'line' : 'bars');

    const series = Array.from(document.querySelectorAll('button[data-series]'));
    const metricLabel = chart.querySelector('.metric-label');
    const setMetric = (metric) => {
      if (metric !== 'users' && metric !== 'new') return;
      chart.dataset.metric = metric;
      if (metricLabel) metricLabel.textContent = metric === 'new' ? 'New installs' : 'Daily active users';
      series.forEach((button) => button.setAttribute('aria-pressed', String(button.dataset.series === metric)));
    };
    series.forEach((button) => button.addEventListener('click', () => setMetric(button.dataset.series)));
    setMetric(chart.dataset.metric === 'new' ? 'new' : 'users');
  }

  const countryReadout = document.getElementById('country-readout');
  const initialCountryReadout = countryReadout ? countryReadout.textContent : '';
  const clearCountry = document.getElementById('clear-country');
  const countries = Array.from(document.querySelectorAll('.map-marker[data-country][data-name][data-users], button.country-select[data-country][data-name][data-users]'));
  const outlines = Array.from(document.querySelectorAll('.map-country[data-country]'));
  let selectedCountry = null;
  let focusMapCountry = () => {};
  const describeCountry = (element) => {
    if (!countryReadout) return;
    if (!element) {
      countryReadout.textContent = initialCountryReadout;
      return;
    }
    const users = count(element.dataset.users);
    countryReadout.textContent = element.dataset.name + ' · ' + number.format(users) + ' active install' + (users === 1 ? '' : 's');
  };
  const restoreCountry = () => describeCountry(countries.find((element) => element.dataset.country === selectedCountry));
  const selectCountry = (country) => {
    selectedCountry = country;
    countries.forEach((element) => {
      const selected = country !== null && element.dataset.country === country;
      element.classList.toggle('is-selected', selected);
      element.setAttribute('aria-pressed', String(selected));
    });
    outlines.forEach((element) => element.classList.toggle('is-selected', country !== null && element.dataset.country === country));
    if (clearCountry) clearCountry.hidden = country === null;
    focusMapCountry(country);
    restoreCountry();
  };
  countries.forEach((element) => {
    element.addEventListener('mouseenter', () => describeCountry(element));
    element.addEventListener('mouseleave', restoreCountry);
    element.addEventListener('focus', () => {
      describeCountry(element);
      focusMapCountry(element.dataset.country);
    });
    element.addEventListener('blur', restoreCountry);
    const toggle = () => selectCountry(selectedCountry === element.dataset.country ? null : element.dataset.country);
    element.addEventListener('click', toggle);
    if (element.tagName.toLowerCase() !== 'button') {
      element.setAttribute('tabindex', '0');
      element.setAttribute('role', 'button');
      element.addEventListener('keydown', (event) => {
        if (event.key !== 'Enter' && event.key !== ' ') return;
        event.preventDefault();
        toggle();
      });
    }
  });
  if (clearCountry) clearCountry.addEventListener('click', () => selectCountry(null));
  selectCountry(null);

  const map = document.querySelector('svg.world-map');
  const zoomIn = document.getElementById('map-zoom-in');
  const zoomOut = document.getElementById('map-zoom-out');
  const zoomReset = document.getElementById('map-zoom-reset');
  const zoomLabel = document.getElementById('map-zoom-level');
  if (map) {
    const bounds = (map.getAttribute('viewBox') || '').trim().split(/[\s,]+/).map(Number);
    if (bounds.length === 4 && bounds.every(Number.isFinite) && bounds[2] > 0 && bounds[3] > 0) {
      let zoom = 1;
      let centerX = bounds[0] + bounds[2] / 2;
      let centerY = bounds[1] + bounds[3] / 2;
      const updateZoom = (value) => {
        zoom = Math.min(2.5, Math.max(1, value));
        const width = bounds[2] / zoom;
        const height = bounds[3] / zoom;
        const x = Math.max(bounds[0], Math.min(bounds[0] + bounds[2] - width, centerX - width / 2));
        const y = Math.max(bounds[1], Math.min(bounds[1] + bounds[3] - height, centerY - height / 2));
        map.setAttribute('viewBox', [x, y, width, height].join(' '));
        if (zoomIn) zoomIn.disabled = zoom >= 2.5;
        if (zoomOut) zoomOut.disabled = zoom <= 1;
        if (zoomReset) {
          zoomReset.disabled = zoom === 1;
          zoomReset.textContent = number.format(zoom) + '×';
        }
        if (zoomLabel) zoomLabel.textContent = Math.round(zoom * 100) + '%';
      };
      focusMapCountry = (country) => {
        if (country === null) {
          centerX = bounds[0] + bounds[2] / 2;
          centerY = bounds[1] + bounds[3] / 2;
        } else {
          const marker = countries.find((element) => element.dataset.country === country && element.tagName.toLowerCase() !== 'button');
          const position = marker && (marker.getAttribute('transform') || '').match(/^translate\(\s*([-\d.]+)[,\s]+([-\d.]+)\s*\)$/);
          if (!position || !Number.isFinite(Number(position[1])) || !Number.isFinite(Number(position[2]))) return;
          centerX = Number(position[1]);
          centerY = Number(position[2]);
        }
        updateZoom(zoom);
      };
      if (zoomIn) zoomIn.addEventListener('click', () => updateZoom(zoom + 0.25));
      if (zoomOut) zoomOut.addEventListener('click', () => updateZoom(zoom - 0.25));
      if (zoomReset) zoomReset.addEventListener('click', () => {
        centerX = bounds[0] + bounds[2] / 2;
        centerY = bounds[1] + bounds[3] / 2;
        updateZoom(1);
      });
      updateZoom(1);
    }
  }

  // A link to a folded section opens it on the way.
  const openSection = (hash) => {
    if (!hash || hash[0] !== '#') return;
    const section = document.getElementById(hash.slice(1));
    if (section && section.tagName.toLowerCase() === 'details') section.open = true;
  };
  document.querySelectorAll('a[href^="#"]').forEach((link) => {
    link.addEventListener('click', () => openSection(link.getAttribute('href')));
  });
  if (typeof location !== 'undefined') openSection(location.hash);
  if (typeof window !== 'undefined') window.addEventListener('hashchange', () => openSection(location.hash));

  root.classList.add('js');
})();
`;

/**
 * The form's preview: the page the app opens (`src/ui/announcement_view.rs`),
 * rebuilt from the fields as they change, as text.
 */
export const ANNOUNCEMENT_SCRIPT = String.raw`
(() => {
  const form = document.getElementById('announcement-form');
  const preview = document.getElementById('announcement-preview');
  if (!form || !preview) return;
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  // The page's own rows: src/ui/announcements_view.rs, and its words in
  // src/ui/theme.rs. The author writes against what a reader will see.
  const draw = () => {
    const value = (name) => { const field = form.elements[name]; return field ? String(field.value).trim() : ''; };
    const kind = value('kind');
    const asks = kind !== 'notice';
    const day = /^\d{4}-(\d\d)-(\d\d)$/.exec(value('ends'));
    const closes = asks && day ? ' · open until ' + months[day[1] - 1] + ' ' + Number(day[2]) : '';
    const rows = [[value('title') || 'Your question', 't'], ['From the author of Alter Zero' + closes, 'd'], ['']];
    if (value('body')) rows.push([value('body')], ['']);
    const typed = form.elements.options.value.split('\n').map((line) => line.trim()).filter(Boolean);
    const options = { yes_no: ['Yes', 'No'], choice: typed, choices: typed }[kind] || [];
    if ((kind === 'choice' || kind === 'choices') && !options.length) options.push('Your first choice');
    // Several choices open on the first row; one choice opens on none, so a
    // second Enter can't send it.
    options.forEach((option, i) => {
      const at = kind === 'choices' && i === 0;
      rows.push([(at ? '❯ ' : '  ') + (i + 1) + '. ' + (kind === 'choices' ? '◯ ' : '') + option, at ? 's' : '']);
    });
    if (kind === 'rating') rows.push(['❯  1  2  3  4  5', 's'], ['  1 is the lowest, 5 the highest', 'd']);
    if (kind === 'text') rows.push(['❯ Write your reply', 'd']);
    else if (asks) rows.push(['']);
    const note = kind !== 'text' && asks && form.elements.reply.checked;
    if (note) rows.push(['  Add a note, if you like', 'd']);
    if (note || kind === 'text') rows.push(['']);
    if (asks) rows.push(['Sent with your app version, system and country, and nothing else about you', 'd'], ['']);
    const keys = { yes_no: ['y/n answer'], choice: ['↑↓ navigate'], choices: ['↑↓ navigate', 'space mark'], rating: ['1-5 rate'], text: ['ctrl+j newline'] }[kind] || [];
    rows.push([[...keys, ...(note ? ['tab note'] : []), ...(asks ? ['enter send'] : []), 'esc close'].join('  '), 'd']);
    preview.textContent = '';
    rows.forEach(([text, dress], i) => {
      const row = document.createElement('span');
      if (dress) row.className = dress;
      row.textContent = text + (i < rows.length - 1 ? '\n' : '');
      preview.append(row);
    });
  };
  form.addEventListener('input', draw);
  draw();
})();
`;
