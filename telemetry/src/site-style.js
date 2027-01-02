// How the website looks (docs/distribution/telemetry.md *The website*): a
// terminal page in the app's own colours. Every colour is a role, so a theme
// is one line of values; the palettes are the ones `src/ui/palette.rs` has,
// with the dim ink a step brighter where a browser needs it to be read.

/** The themes, in the order `t` walks them. `system` follows the browser. */
export const THEMES = [
  ['mocha', 'Mocha'], ['macchiato', 'Macchiato'], ['frappe', 'Frappé'], ['latte', 'Latte'],
  ['nord', 'Nord'], ['dracula', 'Dracula'], ['system', 'System'],
];

const MOCHA = '--page:#181825;--bubble:#313244;--line:#45475a;--faint:#313244;--text:#cdd6f4;--muted:#bac2de;--dim:#9399b2;--accent:#89dceb;--link:#89b4fa;--good:#a6e3a1;--bad:#f38ba8;--warn:#f9e2af;--on-accent:#11111b';
const LATTE = 'color-scheme:light;--page:#eff1f5;--bubble:#dce0e8;--line:#bcc0cc;--faint:#dce0e8;--text:#4c4f69;--muted:#5c5f77;--dim:#64677f;--accent:#06708e;--link:#1a5fe8;--good:#33741f;--bad:#c32547;--warn:#8d5400;--on-accent:#fff';

export const SITE_STYLE = `
@font-face{font-family:"JetBrains Mono";font-weight:400;font-display:swap;src:url(/fonts/jetbrains-mono-regular.woff2) format("woff2")}
@font-face{font-family:"JetBrains Mono";font-weight:700;font-display:swap;src:url(/fonts/jetbrains-mono-bold.woff2) format("woff2")}
:root{color-scheme:dark;${MOCHA};--mono:"JetBrains Mono",ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;--second:color-mix(in srgb,var(--link) 66%,var(--page))}
[data-theme=macchiato]{--page:#1e2030;--bubble:#363a4f;--line:#494d64;--faint:#363a4f;--text:#cad3f5;--muted:#b8c0e0;--dim:#939ab7;--accent:#91d7e3;--link:#8aadf4;--good:#a6da95;--bad:#ed8796;--warn:#eed49f;--on-accent:#181926}
[data-theme=frappe]{--page:#292c3c;--bubble:#414559;--line:#51576d;--faint:#414559;--text:#c6d0f5;--muted:#b5bfe2;--dim:#a5adce;--accent:#99d1db;--link:#8caaee;--good:#a6d189;--bad:#ef9a9b;--warn:#e5c890;--on-accent:#232634}
[data-theme=nord]{--page:#242933;--bubble:#3b4252;--line:#4c566a;--faint:#3b4252;--text:#eceff4;--muted:#d8dee9;--dim:#acb8cb;--accent:#88c0d0;--link:#8fb0d1;--good:#a3be8c;--bad:#dd868e;--warn:#ebcb8b;--on-accent:#2e3440}
[data-theme=dracula]{--page:#21222c;--bubble:#44475a;--line:#4d5066;--faint:#383a4c;--text:#f8f8f2;--muted:#cbd0db;--dim:#adaac4;--accent:#8be9fd;--link:#bd93f9;--good:#50fa7b;--bad:#ff8585;--warn:#ffb86c;--on-accent:#282a36}
[data-theme=latte]{${LATTE}}
@media(prefers-color-scheme:light){[data-theme=system]{${LATTE}}}

*{box-sizing:border-box}
body{margin:0;background:var(--page);color:var(--text);font:400 15px/1.6 var(--mono);overflow-x:clip;-webkit-text-size-adjust:100%}
h1,h2,h3,p,ol,ul,dl,dd,figure,fieldset{margin:0;padding:0}
ol,ul{list-style:none}
fieldset{border:0;min-width:0}
legend{padding:0}
a{color:var(--accent);text-decoration:none}
a:hover{text-decoration:underline;text-underline-offset:.2em}
strong,b{font-weight:700}
button,input,textarea{font:inherit;color:inherit}
button{cursor:pointer}
:focus-visible{outline:2px solid var(--accent);outline-offset:3px;border-radius:4px}
::selection{background:var(--accent);color:var(--on-accent)}
[hidden]{display:none!important}
.dim{color:var(--dim)}
.accent{color:var(--accent)}
.good{color:var(--good)}
.bad{color:var(--bad)}
.sr{position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap}
.skip{position:fixed;left:16px;top:-80px;z-index:9;padding:10px 16px;border-radius:6px;background:var(--accent);color:var(--on-accent)}
.skip:not(:focus){clip-path:inset(50%)}
.skip:focus{top:12px}
.js .no-js,html:not(.js) .js-only,html:not(.js) kbd,html:not(.js) .keys-only{display:none}

.wrap{max-width:1360px;margin:0 auto;padding:24px 32px 36px}
header.top{display:flex;flex-wrap:wrap;align-items:center;gap:4px 28px;padding-bottom:22px}
.brand{color:inherit;font-weight:700}
.brand:hover{text-decoration:none}
.top nav{display:flex;flex-wrap:wrap;gap:4px 12px}
.tab{display:flex;align-items:center;min-height:44px;color:var(--muted);white-space:pre}
.tab::before{content:"  "}
.tab[aria-current]{color:var(--accent);font-weight:700}
.tab[aria-current]::before{content:"❯ "}
.push{margin-left:auto}
.chips{display:flex;gap:4px}
.chip{display:flex;align-items:center;min-height:32px;padding:0 12px;border-radius:5px;color:var(--muted)}
.chip[aria-current]{background:var(--accent);color:var(--on-accent);font-weight:700}
main{display:flex;flex-direction:column;gap:30px}
h1{font-size:30px;line-height:1.25;overflow-wrap:anywhere}
.title{background:linear-gradient(90deg,var(--accent),var(--link));background-clip:text;-webkit-background-clip:text;color:transparent}
.heading{display:flex;flex-wrap:wrap;align-items:end;justify-content:space-between;gap:16px 32px}
.heading>div:first-child{flex:1 1 420px;min-width:0}
.heading p{margin-top:6px}
.actions{display:flex;flex-wrap:wrap;gap:12px}

.button{display:inline-flex;align-items:center;justify-content:center;min-height:44px;padding:0 18px;border:1px solid var(--line);border-radius:8px;background:none;color:var(--text);line-height:1.2;text-align:center}
.button:hover{border-color:var(--accent);text-decoration:none}
.button.main{border-color:var(--accent);background:var(--accent);color:var(--on-accent);font-weight:700}
.button.main:hover{background:color-mix(in srgb,var(--accent) 86%,var(--text))}
.button.danger{color:var(--bad)}
.button.danger:hover{border-color:var(--bad)}
.plain{border:0;padding:0;background:none;color:inherit;text-align:inherit}

.row{display:flex;flex-wrap:wrap;gap:30px 22px}
.row>*{flex:1 1 360px;min-width:0}
.row>.wide{flex:2 1 560px}
.halves{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(520px,100%),1fr));gap:30px 22px}
.thirds{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(300px,100%),1fr));gap:30px 22px}
.panel{position:relative;min-width:0;border:1px solid var(--line);border-radius:10px;padding:26px 24px 20px}
.panel>h2,.panel>.side{position:absolute;top:-12px;padding:0 8px;background:var(--page);font-size:15px;line-height:24px;white-space:nowrap}
.panel>h2{left:16px;max-width:calc(100% - 32px);overflow:hidden;text-overflow:ellipsis;font-weight:700}
.panel>.side{right:16px;color:var(--dim)}
.side a,.side button{color:var(--dim)}
.side button:hover{color:var(--text)}
.side button[aria-pressed=true]{color:var(--accent);font-weight:700}
.rule{height:1px;border:0;margin:14px 0;background:var(--faint)}
.note{margin-top:16px;color:var(--dim)}
.row>.wide{display:flex;flex-direction:column}

.numbers{display:flex;flex-wrap:wrap;gap:24px 32px}
.numbers>div{display:flex;flex-direction:column;flex:1 1 200px}
.numbers dt{order:1;padding-top:6px;color:var(--dim)}
.numbers dd{font-size:44px;line-height:1.1;font-weight:700;letter-spacing:-.04em}
.numbers dd+dd{order:2;font-size:15px;line-height:1.6;font-weight:400;letter-spacing:0}

table{width:100%;border-collapse:collapse}
th,td{padding:7px 0;text-align:left;font-weight:400;vertical-align:middle}
thead th{padding-top:0;color:var(--dim)}
.n{text-align:right;font-variant-numeric:tabular-nums}
.list th{width:44%;padding-right:12px;overflow-wrap:anywhere}
.list .n{width:16%;padding-left:12px}
.list a{color:inherit}
.list tr:hover th{color:var(--accent)}
.gauge{display:block;width:calc(var(--cells)*11px);max-width:100%;height:9px;background:linear-gradient(90deg,var(--ink,var(--accent)) calc(var(--on)*11px),var(--faint) 0);-webkit-mask:url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='11' height='9'%3E%3Cpath d='M3 0h8l-3 9H0z'/%3E%3C/svg%3E") repeat-x;mask:url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='11' height='9'%3E%3Cpath d='M3 0h8l-3 9H0z'/%3E%3C/svg%3E") repeat-x}
details>summary{display:inline-flex;align-items:center;min-height:36px;color:var(--accent);cursor:pointer;list-style:none}
details>summary::-webkit-details-marker{display:none}
details>summary:hover{text-decoration:underline;text-underline-offset:.2em}
details[open]>summary .more,details:not([open])>summary .less{display:none}
.empty{padding:22px 0;color:var(--dim)}

.chart{flex:1;display:grid;grid-template-columns:auto minmax(0,1fr);grid-template-rows:1fr;gap:0 12px}
.scale{display:flex;flex-direction:column;justify-content:space-between;min-height:282px;margin:-10px 0;color:var(--dim);font-size:13px;line-height:20px;text-align:right}
.plot{position:relative;min-height:262px;background:repeating-linear-gradient(to bottom,var(--faint) 0 1px,transparent 1px 25%)}
.bars{position:absolute;inset:0;display:flex;align-items:flex-end;gap:clamp(1px,.5%,5px)}
.bars li{position:relative;flex:1 1 0;min-width:0;height:100%}
.bars button{position:absolute;inset:0;width:100%;border:0;padding:0;background:none}
.bars i{position:absolute;left:0;right:0;bottom:0;height:var(--users);opacity:.82;background:repeating-linear-gradient(to top,var(--accent) 0 6px,transparent 6px 8px)}
.bars.many{gap:0}
.chart[data-series=new] .bars i{height:var(--new)}
.chart[data-series=users] .scale.new,.chart[data-series=new] .scale.users{display:none}
.bars li:last-child i{opacity:1;--accent:var(--link)}
.bars li.here i,.bars button:hover~i{opacity:1;--accent:var(--text)}
.axis{display:flex;justify-content:space-between;padding-top:16px;color:var(--dim);font-size:14px}
.axis,.readout{grid-column:2}
.readout{display:block;padding-top:8px;min-height:32px}

.world{display:flex;flex-wrap:wrap;align-items:center;gap:24px 44px}
.world>:first-child{flex:2.3 1 560px;min-width:0}
.world>:last-child{flex:1 1 340px;min-width:0}
.map{display:block;width:100%;height:auto}
.land{stroke:color-mix(in srgb,var(--dim) 30%,var(--page))}
.lit{stroke:var(--accent)}
.lit.l2{stroke:color-mix(in srgb,var(--accent) 74%,var(--page))}
.lit.l1{stroke:color-mix(in srgb,var(--accent) 48%,var(--page))}
.lit:hover,.lit.here{stroke:var(--text)}
.list tr.here th{color:var(--accent)}

.choices{display:flex;flex-direction:column;gap:20px}
.choices>li{--ink:var(--second)}
.choices>.top{--ink:var(--accent)}
.choices .words{display:flex;justify-content:space-between;gap:16px;color:inherit}
.choices .words span:first-child{overflow-wrap:anywhere}
.choices .top .words span:first-child{color:var(--accent);font-weight:700}
.cells{display:block;height:14px;margin-top:7px;background:linear-gradient(90deg,var(--ink) calc(var(--on)*2%),var(--faint) 0);-webkit-mask:repeating-linear-gradient(90deg,#000 0 calc(2% - 3px),transparent 0 2%);mask:repeating-linear-gradient(90deg,#000 0 calc(2% - 3px),transparent 0 2%)}
.scroll{overflow-x:auto}
.grid th[scope=row]{padding-right:16px;white-space:nowrap}
.grid td,.grid thead .n{padding-left:16px}
.grid thead th span{display:inline-block;max-width:20ch;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;vertical-align:bottom}
.grid .best{color:var(--accent);font-weight:700}
.grid .low{color:var(--dim)}

.replies{display:flex;flex-direction:column;gap:20px}
.said{display:flex;gap:12px;padding:8px 14px;background:var(--bubble);white-space:pre-wrap;overflow-wrap:anywhere}
.said::before{content:"❯";color:var(--accent)}
.from{display:flex;flex-wrap:wrap;gap:0 12px;padding:6px 14px 0;color:var(--dim)}
.from::before{content:"";flex:none;width:7px;height:.85em;border:solid var(--dim);border-width:0 0 1px 1px}
.from>span{flex:1 1 200px}
.from b{color:var(--text);font-weight:400}
.from form{display:inline}
.from button{color:var(--dim)}
.from button:hover{color:var(--bad)}
.tags{display:flex;flex-wrap:wrap;align-items:center;gap:8px 12px}
.tag{display:inline-flex;align-items:center;gap:8px;min-height:32px;padding:0 12px;border-radius:5px;background:var(--bubble);color:var(--text)}

.live>li{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:10px 32px;padding:14px 0;border-top:1px solid var(--faint)}
.live>li:first-child{border-top:0;padding-top:0}
.live>li:last-child{padding-bottom:0}
.live>li:has(.grow){align-items:start}
.live>li>div:first-child,.live .grow{flex:1 1 420px;min-width:0}
.live a.name{font-size:17px;font-weight:700;color:var(--text);overflow-wrap:anywhere}
.live a.name:hover{color:var(--accent)}
.lead{display:flex;align-items:center;gap:12px;white-space:nowrap}
.lead span:first-child{overflow:hidden;text-overflow:ellipsis;max-width:26ch}
.state::before{content:"● ";color:var(--dim)}
.state.on::before{color:var(--good)}

.field{display:block;margin-top:22px}
form>.field:first-child,.pair .field{margin-top:0}
.actions.field{display:flex}
.label{display:flex;justify-content:space-between;gap:16px;padding-bottom:6px;font-weight:700}
.label span{color:var(--dim);font-weight:400}
.input{display:block;width:100%;min-height:46px;padding:10px 14px;border:1px solid var(--line);border-radius:8px;background:none}
textarea.input{resize:vertical;field-sizing:content;min-height:96px}
.input:hover{border-color:var(--dim)}
.input:focus-visible{border-color:var(--accent);outline-offset:0;border-radius:8px}
.input::placeholder{color:var(--dim);opacity:1}
.input[aria-invalid=true]{border-color:var(--bad)}
.input:disabled,.option:has(:disabled){opacity:.6;cursor:not-allowed}
.wrong{display:block;padding-top:6px;color:var(--bad)}
.compose>form{container-type:inline-size}
.kinds{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px}
@container(min-width:560px){.kinds{grid-template-columns:repeat(4,minmax(0,1fr))}}
.kind{position:relative;display:block;padding:12px 14px;border:1px solid var(--line);border-radius:8px;cursor:pointer}
.kind:hover{border-color:var(--dim)}
.kind:has(:checked){border-color:var(--accent)}
.kind:has(:checked) b{color:var(--accent)}
.kind:has(:focus-visible){outline:2px solid var(--accent);outline-offset:3px}
.kind:has(:disabled){opacity:.6;cursor:not-allowed}
.kind input{position:absolute;opacity:0;inset:0;margin:0;cursor:inherit}
.kind span{display:block;color:var(--dim);font-size:14px}
.option{display:flex;align-items:center;gap:12px;min-height:40px;cursor:pointer}
.option input{flex:none;display:grid;place-items:center;width:20px;height:20px;margin:0;appearance:none;border:1px solid var(--dim);border-radius:5px;background:none;cursor:inherit}
.option input::before{content:"✓";color:var(--on-accent);font-weight:700;line-height:1;visibility:hidden}
.option input:checked{border-color:var(--accent);background:var(--accent)}
.option input:checked::before{visibility:visible}
.for-poll,.for-comment{margin-top:22px}
form:has([value=poll]:checked) .for-comment{margin-top:0}
.for-poll .field{margin-bottom:8px}
.inline{display:flex;flex-wrap:wrap;gap:0 28px}
.pair{margin-top:22px;display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:12px 16px}
form:not(:has([value=poll]:checked)) .for-poll,form:has([value=text]:checked) .for-comment{display:none}
.compose{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:30px 22px;align-items:start}
.beside{position:sticky;top:24px}
.term{font-size:14px;white-space:pre-wrap;overflow-wrap:anywhere}
.term hr{height:1px;margin:.8em 0;border:0;background:var(--dim)}
.term .block{padding:0 2ch}
.term .block+.block{margin-top:1.6em}
.term .line{white-space:pre;overflow:hidden}
.term .address{color:var(--link);text-decoration:underline;text-underline-offset:.2em}
.term .pick{display:flex;gap:1ch}
.term .pick.here{color:var(--accent)}
.term .pick.here b{font-weight:700}
.term .pick b{font-weight:400}
.term .caret{background:var(--text);color:var(--page)}
.pages{display:flex;gap:24px;padding-top:22px}
.away{color:var(--dim)}
.away>summary{color:var(--dim)}
.away .button{margin-top:14px}
.narrow{width:100%;max-width:560px;margin:8vh auto 0}
.command{display:block;margin:12px 0;padding:10px 14px;border-radius:8px;background:var(--bubble);overflow-x:auto;white-space:pre}

footer{display:flex;flex-wrap:wrap;gap:4px 28px;padding-top:26px;color:var(--dim)}
footer a,footer button,footer .keys-only{display:inline-flex;align-items:center;min-height:36px;gap:1ch;color:var(--dim)}
footer a:hover,footer button:hover{color:var(--text);text-decoration:none}
kbd{font:inherit;color:var(--accent)}
.about{max-width:90ch;padding-top:14px;color:var(--dim);font-size:14px}

@media(max-width:960px){.compose{grid-template-columns:minmax(0,1fr)}.beside{position:static}}
@media(max-width:640px){
.wrap{padding:16px 16px 28px}
.numbers>div{flex-basis:40%}
.numbers dd{font-size:34px}
.numbers dd+dd{font-size:15px}
.panel{padding:24px 16px 16px}
.panel>h2{left:10px}.panel>.side{right:10px}
.top .push{margin-left:0}
footer kbd,footer .keys-only{display:none}
.scale{min-height:220px}.plot{min-height:200px}
}
@media(pointer:coarse){.chip{min-height:44px}footer a,footer button{min-height:44px}}
@media(prefers-reduced-motion:no-preference){.button,.input,.kind,a{transition:color .12s,border-color .12s,background-color .12s}}
@media(forced-colors:active){.gauge,.cells,.bars i{forced-color-adjust:none}.title{background:none;color:CanvasText}}
`;
