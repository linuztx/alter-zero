// The site's look (docs/distribution/telemetry.md *The dashboard*): panels of
// lit glass over a background scene. Everything is coloured by role, so a
// theme is its table of roles and the scene it stands in front of. The last
// six tables mirror the editor families in Alter Zero's own /theme picker.
const DARK = 'color-scheme:dark;--lit:#ffffff21;--shade:#00000073;--on-accent:#06151c;';
const LIGHT = 'color-scheme:light;--lit:#ffffffe6;--shade:#1b3a5333;--on-accent:#fff;';
const THEMES = {
  aurora: `${DARK}--bg:#071523;--panel:#0b1e2dc4;--surface-2:#8fd8e81f;--field:#04111bb3;--text:#eaf6f8;--muted:#aec6cf;--dim:#9ab4be;--border:#9fd9e629;--hero:#fff;--hero-dim:#e3f2f5;--accent:#6fe3d0;--purple:#b79bff;--blue:#7cc4ff;--good:#8ce99a;--peach:#ffb07c;--red:#ff8fa3`,
  ridge: `${LIGHT}--bg:#c9d4ec;--panel:#ffffffd9;--surface-2:#3c5a8f1c;--field:#ffffffb8;--text:#17233d;--muted:#46536f;--dim:#55617b;--border:#3c5a8f2e;--hero:#14213d;--hero-dim:#2f3d5c;--accent:#2f5fb3;--purple:#7a4fc0;--blue:#2b7fb8;--good:#2b7a45;--peach:#c2542b;--red:#b8304d`,
  tide: `${DARK}--bg:#06324a;--panel:#04222fc7;--surface-2:#a8f2ff1f;--field:#021620b3;--text:#e8fbff;--muted:#a9cbd4;--dim:#97bbc5;--border:#a8f2ff2b;--hero:#fff;--hero-dim:#dff6fa;--accent:#7fe9f5;--purple:#b6b0ff;--blue:#7ab8ff;--good:#8ff0b5;--peach:#ffc07a;--red:#ff97a5`,
  atlas: `${LIGHT}--bg:#d3e5e8;--panel:#ffffffe0;--surface-2:#1d52611a;--field:#ffffffb8;--text:#12303a;--muted:#42606a;--dim:#4d6973;--border:#1d526129;--hero:#0e2c36;--hero-dim:#1f404b;--accent:#0b7285;--purple:#6b53b8;--blue:#2067b0;--good:#2d7a4b;--peach:#bb5426;--red:#b3344c`,
  mocha: `${DARK}--bg:#11111b;--panel:#1e1e2ed1;--surface-2:#cdd6f41a;--field:#11111bb3;--text:#cdd6f4;--muted:#a6adc8;--dim:#9399b2;--border:#cdd6f424;--hero:#eef1fc;--hero-dim:#bac2de;--accent:#89dceb;--purple:#cba6f7;--blue:#89b4fa;--good:#a6e3a1;--peach:#fab387;--red:#f38ba8`,
  macchiato: `${DARK}--bg:#181926;--panel:#24273ad1;--surface-2:#cad3f51a;--field:#181926b3;--text:#cad3f5;--muted:#a5adcb;--dim:#979fbd;--border:#cad3f524;--hero:#eef1fc;--hero-dim:#b8c0e0;--accent:#91d7e3;--purple:#c6a0f6;--blue:#8aadf4;--good:#a6da95;--peach:#f5a97f;--red:#ed8796`,
  frappe: `${DARK}--bg:#232634;--panel:#303446d1;--surface-2:#c6d0f51a;--field:#232634b3;--text:#c6d0f5;--muted:#b0b8d8;--dim:#a5adce;--border:#c6d0f526;--hero:#f0f3fd;--hero-dim:#c1cae9;--accent:#99d1db;--purple:#ca9ee6;--blue:#8caaee;--good:#a6d189;--peach:#ef9f76;--red:#e78284`,
  latte: `${LIGHT}--bg:#e6e9ef;--panel:#ffffffdb;--surface-2:#4c4f6917;--field:#ffffffb8;--text:#3f4259;--muted:#5c5f77;--dim:#62657c;--border:#4c4f6926;--hero:#35384d;--hero-dim:#565971;--accent:#087d9f;--purple:#8839ef;--blue:#1e66f5;--good:#387e25;--peach:#b75a16;--red:#c32547`,
  nord: `${DARK}--bg:#242933;--panel:#2e3440d1;--surface-2:#eceff41a;--field:#242933b3;--text:#eceff4;--muted:#c3cbd8;--dim:#acb8cb;--border:#eceff424;--hero:#fff;--hero-dim:#d3dae5;--accent:#88c0d0;--purple:#c5a3be;--blue:#93b3d4;--good:#a3be8c;--peach:#ebcb8b;--red:#dd8b93`,
  dracula: `${DARK}--bg:#1e1f29;--panel:#282a36d1;--surface-2:#f8f8f21a;--field:#191a22b3;--text:#f8f8f2;--muted:#c6c5d6;--dim:#adaac4;--border:#f8f8f222;--hero:#fff;--hero-dim:#d8d6e6;--accent:#8be9fd;--purple:#bd93f9;--blue:#a4baff;--good:#50fa7b;--peach:#ffb86c;--red:#ff79c6`,
};
const SCENE_OF = { aurora: 'aurora', ridge: 'ridge', tide: 'tide', atlas: 'atlas' };
const shows = (name) => `.scene-${SCENE_OF[name] ?? 'contour'}{display:block}`;
const tables = Object.entries(THEMES)
  .map(([name, roles]) => `:root[data-theme="${name}"]{${roles}}:root[data-theme="${name}"] ${shows(name)}`).join('\n');

export const DASHBOARD_STYLE = `
:root{--r:20px;--r2:11px;--mono:ui-monospace,SFMono-Regular,Consolas,"Liberation Mono",monospace;--lift:inset 0 1px 0 var(--lit),0 1px 2px var(--shade),0 22px 44px -22px var(--shade)}
.scene svg{display:none}
${tables}
@media(prefers-color-scheme:dark){:root[data-theme="system"]{${THEMES.aurora}}:root[data-theme="system"] ${shows('aurora')}}
@media not all and (prefers-color-scheme:dark){:root[data-theme="system"]{${THEMES.ridge}}:root[data-theme="system"] ${shows('ridge')}}

*{box-sizing:border-box;min-width:0}
html{scroll-behavior:smooth;scroll-padding-top:96px;background:var(--bg)}
body{margin:0;color:var(--text);font:16px/1.5 ui-sans-serif,system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased;overflow-x:clip}
.scene{position:fixed;inset:0;z-index:-1;overflow:hidden;background:radial-gradient(60vw 55vh at 8% -8%,color-mix(in srgb,var(--accent) 34%,transparent),transparent 72%),radial-gradient(55vw 60vh at 102% 12%,color-mix(in srgb,var(--purple) 32%,transparent),transparent 72%),radial-gradient(80vw 60vh at 55% 112%,color-mix(in srgb,var(--blue) 30%,transparent),transparent 72%),var(--bg)}
.scene svg{position:absolute;inset:0;width:100%;height:100%}
.scene-contour{color:var(--text);opacity:.07}
button,input,textarea,select{font:inherit;color:inherit}
button,select,summary{cursor:pointer}
a{color:inherit;text-decoration:none}
:focus-visible{outline:2px solid var(--accent);outline-offset:3px}
::selection{background:var(--accent);color:var(--on-accent)}
[hidden]{display:none!important}
.enhanced{display:none!important}.js .enhanced{display:flex!important}
.icon{width:18px;height:18px;flex:none}
.sr-only{position:absolute;width:1px;height:1px;margin:-1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap}
.skip-link{position:fixed;top:-100px;left:20px;z-index:20;background:var(--accent);color:var(--on-accent);padding:12px 20px;border-radius:var(--r2)}.skip-link:focus{top:12px}
.muted{color:var(--muted)}

.topbar,.card,.kpi{background:linear-gradient(180deg,color-mix(in srgb,var(--panel) 92%,var(--lit)),var(--panel) 42%);border:1px solid var(--border);box-shadow:var(--lift);-webkit-backdrop-filter:blur(20px) saturate(1.35);backdrop-filter:blur(20px) saturate(1.35)}
@media(prefers-reduced-transparency:reduce){.topbar,.card,.kpi{background:color-mix(in srgb,var(--panel) 50%,var(--bg));-webkit-backdrop-filter:none;backdrop-filter:none}}
.topbar{position:sticky;top:14px;z-index:5;max-width:1240px;width:calc(100% - 32px);margin:14px auto 0;border-radius:17px;padding:8px 10px 8px 14px;display:flex;align-items:center;gap:8px 20px;flex-wrap:wrap}
.brand{display:flex;align-items:center;gap:10px;font-weight:650;letter-spacing:-.01em}
.brand-mark{display:grid;place-items:center;width:32px;height:32px;border-radius:10px;color:var(--on-accent);background:linear-gradient(145deg,color-mix(in srgb,var(--accent) 78%,#fff),var(--accent) 45%,var(--blue));box-shadow:inset 0 1px 0 #ffffff80,0 4px 10px -3px var(--shade)}
.pages{display:flex;gap:3px}
.pages a,.window-picker a,.seg button{padding:8px 13px;border-radius:var(--r2);font-size:14px;color:var(--muted);border:0;background:none}
.pages a:hover,.window-picker a:hover,.seg button:hover{color:var(--text)}
.pages [aria-current],.window-picker [aria-current],.seg [aria-pressed=true]{color:var(--text);background:var(--surface-2);box-shadow:inset 0 1px 0 var(--lit),0 1px 3px -1px var(--shade)}
.tools{margin-left:auto;display:flex;align-items:center;gap:6px}
.tool,.theme-control{display:flex;align-items:center;gap:7px;min-height:38px;padding:0 12px;border-radius:var(--r2);border:0;background:none;font-size:14px;color:var(--muted)}
.tool:hover,.theme-control:hover{color:var(--text);background:var(--surface-2)}
.theme-control select{border:0;background:none;font-size:14px;max-width:150px;padding:8px 0}.theme-control option,.theme-control optgroup{background:var(--bg);color:var(--text)}

main{max-width:1240px;width:calc(100% - 32px);margin:0 auto;padding:clamp(34px,6vw,72px) 0 30px;display:grid;gap:18px}
.hero{display:flex;flex-wrap:wrap;align-items:end;justify-content:space-between;gap:18px 30px;margin-bottom:clamp(8px,2vw,22px)}
.hero p{text-shadow:0 0 9px var(--bg),0 0 20px var(--bg)}.hero .status{text-shadow:none}
h1{margin:0;font-size:clamp(33px,5.2vw,62px);line-height:1.02;letter-spacing:-.04em;font-weight:690;color:var(--hero);max-width:19ch;text-wrap:balance}
.hero p{margin:12px 0 0;color:var(--hero-dim);font-size:17px;max-width:62ch}
.window-picker,.seg{display:flex;gap:3px;padding:4px;border-radius:15px;background:var(--field);border:1px solid var(--border)}
.hero .window-picker{background:var(--panel);box-shadow:var(--lift)}
.grid{display:grid;grid-template-columns:repeat(12,minmax(0,1fr));gap:18px}
.w3{grid-column:span 3}.w4{grid-column:span 4}.w5{grid-column:span 5}.w6{grid-column:span 6}.w7{grid-column:span 7}.w8{grid-column:span 8}.w12{grid-column:1/-1}
.card{border-radius:var(--r);padding:22px}
.card-heading{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:start;gap:10px 16px;margin-bottom:14px}
h2{margin:0;font-size:17px;letter-spacing:-.01em;font-weight:640}
.card-heading p,.card-note{margin:2px 0 0;font-size:14px;color:var(--muted)}
.card-note{margin-top:14px}

.kpis{display:grid;gap:18px;grid-template-rows:repeat(3,1fr)}
.kpi{border-radius:var(--r);padding:17px 22px;display:flex;flex-direction:column;justify-content:center}
.kpi b{font-size:clamp(30px,3.1vw,42px);line-height:1.1;letter-spacing:-.035em;font-weight:640;font-variant-numeric:tabular-nums}
.kpi span{font-size:14px;color:var(--muted)}

.activity-card{display:flex;flex-direction:column}
.chart-tools{display:flex;flex-wrap:wrap;gap:8px}.chart-tools button{padding:6px 11px}
#activity-chart{display:flex;flex-direction:column;flex:1}
.chart-meta{display:flex;flex-wrap:wrap;justify-content:space-between;gap:4px 16px;font-size:14px;color:var(--muted)}
.chart-meta output{color:var(--text);font-variant-numeric:tabular-nums}
.chart-plot{display:grid;grid-template-columns:auto minmax(0,1fr);gap:10px;flex:1;min-height:230px;margin-top:12px}
.chart-scale{display:flex;flex-direction:column;justify-content:space-between;font-size:13px;color:var(--dim);text-align:right;margin:-9px 0;font-variant-numeric:tabular-nums}
.plot-inner{position:relative}
.chart-grid{position:absolute;inset:0;display:flex;flex-direction:column;justify-content:space-between}.chart-grid span{height:1px;background:var(--border)}
.bars{position:absolute;inset:0;margin:0;padding:0;list-style:none;display:flex;gap:min(4px,calc(100%/var(--day-count)/5))}
.bar-slot{flex:1;position:relative}
.bar-users,.bar-new{position:absolute;inset:auto 0 0;border-radius:6px 6px 2px 2px;transition:height .25s}
.bar-users{height:var(--h);background:linear-gradient(180deg,color-mix(in srgb,var(--accent) 80%,#fff),var(--accent) 30%,color-mix(in srgb,var(--accent) 45%,var(--blue)));box-shadow:inset 0 1px 0 #ffffff73,inset 1px 0 0 #ffffff26}
.bar-new{height:0;background:linear-gradient(180deg,color-mix(in srgb,var(--purple) 80%,#fff),var(--purple) 40%,color-mix(in srgb,var(--purple) 60%,var(--blue)));box-shadow:inset 0 1px 0 #ffffff73}
[data-metric=new] .bar-users{height:0}[data-metric=new] .bar-new{height:var(--n)}
.bar-slot:hover .bar-users,.bar-slot.is-active .bar-users{background:linear-gradient(180deg,color-mix(in srgb,var(--peach) 75%,#fff),var(--peach) 45%,color-mix(in srgb,var(--peach) 70%,var(--red)));filter:drop-shadow(0 0 9px color-mix(in srgb,var(--peach) 55%,transparent))}
.chart-hit{position:absolute;inset:0;border:0;background:none;padding:0;border-radius:5px}
.line-chart{position:absolute;inset:0;width:100%;height:100%;overflow:visible;display:none}
.line-chart polyline{fill:none;stroke-width:2.5;stroke-linejoin:round;vector-effect:non-scaling-stroke}
.line-users polyline{stroke:var(--accent)}.line-new polyline{stroke:var(--purple)}.line-users polygon,.line-users circle{fill:var(--accent)}.line-new polygon,.line-new circle{fill:var(--purple)}.line-area{opacity:.16}
[data-view=line] .line-chart{display:block}[data-view=line] .bar-users,[data-view=line] .bar-new{opacity:0}
[data-metric=users] .line-new,[data-metric=new] .line-users{display:none}
.chart-axis{display:flex;justify-content:space-between;font-size:13px;color:var(--dim);margin:8px 0 0 38px}
.chart-empty{display:grid;place-items:center;align-content:center;gap:5px;min-height:260px;color:var(--muted);text-align:center;font-size:14px}.chart-empty strong{color:var(--text);font-size:16px}.chart-empty .icon{width:30px;height:30px;color:var(--accent)}

table{width:100%;border-collapse:collapse;font-size:15px}
th,td{padding:8px 0;text-align:left;font-weight:400;border-top:1px solid var(--border)}
thead th{font-size:13px;color:var(--dim);border:0;padding-top:0}
.n{text-align:right;font-variant-numeric:tabular-nums;padding-left:12px}
.share{width:34%;padding-left:14px}
.name{display:flex;align-items:center;gap:8px}.txt{overflow-wrap:anywhere}
.code{font:13px var(--mono);color:var(--dim)}
.meter,.track{display:block;height:8px;border-radius:9px;background:var(--surface-2);box-shadow:inset 0 1px 2px var(--shade);overflow:hidden}
.meter span,.track span{display:block;height:100%;border-radius:9px;background:linear-gradient(180deg,color-mix(in srgb,var(--tone,var(--accent)) 72%,#fff),var(--tone,var(--accent)) 55%)}
.empty-cell{color:var(--muted);padding:14px 0;font-size:14px}
.more-rows summary,.text-button{font-size:14px;color:var(--accent);display:flex;align-items:center;gap:5px;padding:9px 0 0;background:none;border:0}.more-rows summary .icon{width:13px;height:13px}.more-rows[open] summary .icon{transform:rotate(90deg)}.more-rows thead{display:none}
summary{list-style:none}summary::-webkit-details-marker{display:none}
.country-select{display:flex;align-items:center;gap:9px;width:100%;border:0;background:none;padding:0;text-align:left;font-size:15px}.country-select:hover .country-name,.country-select[aria-pressed=true] .country-name{color:var(--accent)}
.flag{font-size:17px}

.geography{display:grid;grid-template-columns:minmax(0,1fr) 370px;gap:8px 34px;align-items:start}
.map-toolbar{display:flex;justify-content:space-between;align-items:center;gap:12px;min-height:40px;font-size:14px;color:var(--muted)}
.world-map{display:block;width:100%;height:auto;--border:color-mix(in srgb,var(--text) 22%,transparent)}
.map-land{filter:drop-shadow(0 5px 5px var(--shade))}
.map-country.is-active{fill-opacity:.42}.map-country.is-selected{fill:var(--peach);fill-opacity:.6}
.map-marker{cursor:pointer;outline:none}.map-marker:hover .map-marker-halo,.map-marker:focus-visible .map-marker-halo,.map-marker.is-selected .map-marker-halo{fill-opacity:.45;stroke:var(--accent)}
.map-status{display:none}
.map-footnote{display:flex;flex-wrap:wrap;gap:2px 16px;font-size:13px;color:var(--dim)}
.country-inspector{display:flex;align-items:center;justify-content:space-between;gap:12px;font-size:15px;margin-top:10px;min-height:42px;padding:8px 14px;background:var(--field);border:1px solid var(--border);border-radius:var(--r2)}.country-inspector .text-button{padding:0}

.chips{display:flex;flex-wrap:wrap;gap:8px}
.places{display:grid;gap:13px}.places div{display:grid;grid-template-columns:1fr auto;gap:5px}.places .track{grid-column:1/-1}
.columns{display:flex;align-items:end;gap:10px;height:170px;margin-top:10px}
.columns div{flex:1;height:100%;display:flex;flex-direction:column;justify-content:end;align-items:center;gap:6px;font-size:13px;color:var(--muted);text-align:center}.columns b{color:var(--text);font-weight:600;font-variant-numeric:tabular-nums}
.columns i{display:block;width:100%;max-width:54px;min-height:2px;border-radius:7px 7px 3px 3px;background:linear-gradient(180deg,color-mix(in srgb,var(--tone,var(--blue)) 72%,#fff),var(--tone,var(--blue)) 55%);box-shadow:inset 0 1px 0 #ffffff73}
.daily-data summary{display:flex;align-items:center;justify-content:space-between;gap:12px}.daily-data summary span{color:var(--muted);font-size:14px;display:flex;align-items:center;gap:6px}.daily-data[open] summary .icon{transform:rotate(90deg)}
.daily-scroll{max-height:420px;overflow:auto;margin-top:14px}
footer{font-size:14px;color:var(--muted);display:flex;flex-wrap:wrap;gap:8px 24px;justify-content:space-between}footer p{margin:0;max-width:78ch}footer a{color:var(--accent)}

.button{display:inline-flex;align-items:center;justify-content:center;gap:8px;min-height:42px;padding:0 17px;border-radius:var(--r2);border:1px solid var(--border);background:linear-gradient(180deg,color-mix(in srgb,var(--panel) 70%,var(--lit)),var(--panel));box-shadow:inset 0 1px 0 var(--lit),0 4px 12px -6px var(--shade);font-size:15px;font-weight:560}
.button:hover{border-color:var(--accent)}
.button.primary{border-color:transparent;color:var(--on-accent);background:linear-gradient(180deg,color-mix(in srgb,var(--accent) 80%,#fff),var(--accent) 60%);box-shadow:inset 0 1px 0 #ffffff8c,0 8px 20px -8px color-mix(in srgb,var(--accent) 70%,#000)}
.button.primary:hover{filter:brightness(1.06)}.button.danger{color:var(--red)}
.actions{display:flex;flex-wrap:wrap;gap:8px}.actions form{display:contents}
.status{display:inline-block;padding:2px 10px;border-radius:99px;font-size:13px;font-weight:600;background:var(--surface-2);color:var(--muted);margin-right:6px}.hero .status:not(.live){background:var(--bg);color:var(--hero-dim)}.status.live{background:var(--good);color:var(--on-accent)}
.list{list-style:none;margin:0 -10px;padding:0}.list a{display:block;padding:11px 12px;border-radius:13px}.list a:hover{background:var(--surface-2)}.list [aria-current]{background:var(--surface-2);box-shadow:inset 0 1px 0 var(--lit)}
.list b{display:block;font-weight:580;line-height:1.35;overflow-wrap:anywhere}.list small{font-size:14px;color:var(--muted)}
.stack{display:grid;gap:18px;align-content:start}
.votes{display:grid;gap:17px}.vote{display:grid;grid-template-columns:minmax(0,1fr) auto;align-items:baseline;gap:6px 14px}.vote b{font-weight:600;font-size:17px;overflow-wrap:anywhere}.vote em{font-style:normal;font-size:27px;letter-spacing:-.03em;font-weight:660;font-variant-numeric:tabular-nums}.vote em small{font-size:14px;font-weight:400;letter-spacing:0;color:var(--muted);margin-left:8px}.vote .track{grid-column:1/-1;height:18px}
.split{display:grid;gap:12px}.split div{display:grid;grid-template-columns:minmax(64px,124px) minmax(0,1fr) 3.2em;align-items:center;gap:12px;font-size:15px}.split small{text-align:right;font-size:14px;color:var(--muted)}
.segments{display:flex;gap:2px;height:14px;border-radius:9px;overflow:hidden;background:var(--surface-2)}.segments i{background:linear-gradient(180deg,color-mix(in srgb,var(--tone) 72%,#fff),var(--tone) 55%)}
.replies{list-style:none;margin:0;padding:0;display:grid;gap:10px}.replies li{background:var(--field);border:1px solid var(--border);border-radius:15px;padding:13px 16px}.replies p{margin:0 0 5px;white-space:pre-wrap;overflow-wrap:anywhere}.replies small{font-size:14px;color:var(--muted)}.replies .status{color:var(--text)}
.details{white-space:pre-wrap;overflow-wrap:anywhere;margin:0}

.form label,.form legend{display:block;font-size:14px;color:var(--muted);margin:0 0 6px;padding:0}.form fieldset{border:0;margin:0;padding:0}.form{display:grid;gap:18px}
.form input:not([type=radio],[type=checkbox]),.form textarea{width:100%;background:var(--field);border:1px solid var(--border);border-radius:var(--r2);box-shadow:inset 0 2px 4px -1px var(--shade);padding:11px 13px;min-height:46px}.form textarea{resize:vertical;display:block}
.form ::placeholder{color:var(--dim);opacity:1}
.pill{position:relative;display:inline-flex!important;align-items:center;min-height:42px;padding:0 15px!important;margin:0!important;border-radius:var(--r2);border:1px solid var(--border);background:var(--field);color:var(--text)!important;font-size:15px!important;cursor:pointer}.pill input{position:absolute;opacity:0;inset:0;margin:0;cursor:pointer}
.pill:has(:checked){border-color:transparent;color:var(--on-accent)!important;background:linear-gradient(180deg,color-mix(in srgb,var(--accent) 80%,#fff),var(--accent) 60%);box-shadow:inset 0 1px 0 #ffffff8c}.pill:has(:focus-visible){outline:2px solid var(--accent);outline-offset:3px}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}
.form:not(:has([value=choice]:checked,[value=choices]:checked)) .for-choices,.form:has([value=notice]:checked,[value=text]:checked) .for-reply{display:none}
.error{margin:0;padding:12px 15px;border-radius:var(--r2);border:1px solid var(--red);color:var(--text);background:color-mix(in srgb,var(--red) 16%,transparent)}
.preview{position:sticky;top:96px}
.preview pre{margin:0;padding:16px 15px;border-radius:14px;background:#1e1e2e;color:#cdd6f4;font:13px/1.5 var(--mono);white-space:pre-wrap;overflow-wrap:anywhere;box-shadow:inset 0 1px 0 #ffffff1f,0 14px 30px -16px #000a;min-height:220px}
.preview .t{font-weight:700;color:#89dceb}.preview .d{color:#9399b2}.preview .s{color:#89dceb;font-weight:700}
.notice{max-width:640px;margin:8vh auto}.notice h1{font-size:30px;color:var(--text)}

@media(max-width:1020px){.w3{grid-column:span 6}.w4,.w5,.w7,.w8{grid-column:1/-1}.kpis{grid-template:none/repeat(3,1fr)}.geography{grid-template-columns:minmax(0,1fr)}.preview{position:static}}
@media(max-width:620px){.grid,main,.kpis,.stack{gap:12px}.w3,.w6{grid-column:1/-1}.card{padding:18px 16px}.kpi{padding:13px 12px}.kpi span{font-size:13px;line-height:1.35}.topbar{position:static;gap:6px 8px}.pages{order:1;width:100%}.tools{gap:0}.tool,.theme-control{padding:0 9px}.theme-control select{width:88px}.tool span{display:none}.pair{grid-template-columns:1fr}.chart-plot{min-height:190px}.split div{grid-template-columns:96px minmax(0,1fr) 3em;gap:9px}}
@media(prefers-reduced-motion:reduce){*{transition:none!important;scroll-behavior:auto!important}}
`;
