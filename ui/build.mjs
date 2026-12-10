import { build } from "esbuild";
import { mkdirSync, writeFileSync } from "fs";
import { dirname, resolve } from "path";
import { fileURLToPath } from "url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = __dirname;
const dist = resolve(root, "dist");

mkdirSync(dist, { recursive: true });

const result = await build({
  entryPoints: [resolve(root, "src/main.ts")],
  bundle: true,
  minify: true,
  format: "iife",
  target: ["es2020"],
  write: false,
  platform: "browser",
});

const js = result.outputFiles[0].text;
const html = `<!doctype html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta name="color-scheme" content="light dark" />
  <title>EcoLLM Gauge</title>
  <style>
    :root {
      color-scheme: light dark;
      --bg: var(--color-background-primary, #0b1020);
      --surface: var(--color-background-secondary, #141b2d);
      --surface2: var(--color-background-tertiary, #1b2540);
      --text: var(--color-text-primary, #e8eefc);
      --muted: var(--color-text-secondary, #a9b7d0);
      --border: var(--color-border-primary, rgba(148,163,184,.22));
      --green: #10b981;
      --amber: #f59e0b;
      --red: #ef4444;
      --teal: #14b8a6;
      --radius: var(--border-radius-md, 12px);
      --font: var(--font-sans, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif);
      --mono: var(--font-mono, ui-monospace, SFMono-Regular, Consolas, monospace);
    }
    * { box-sizing: border-box; }
    [hidden] { display: none !important; }
    html, body { margin: 0; padding: 0; background: transparent; }
    body {
      padding: 4px; font-family: var(--font); color: var(--text); line-height: 1.35;
      -webkit-font-smoothing: antialiased;
    }
    .ec-gauge { display: inline-block; position: relative; max-width: 100%; }
    .chip-wrap { position: relative; display: inline-block; max-width: 100%; }
    .mono { font-family: var(--mono); font-variant-numeric: tabular-nums; }
    .muted { color: var(--muted); }
    .row { display: flex; gap: 8px; align-items: center; }

    /* Chip button */
    .chip {
      --chip-color: var(--green);
      display: inline-flex; align-items: center; gap: 8px; height: 40px; max-width: 100%;
      padding: 0 12px 0 10px; border-radius: 999px; cursor: pointer;
      color: var(--text); background: var(--surface);
      border: 1px solid var(--chip-color);
      box-shadow: 0 2px 10px rgba(0,0,0,.14), inset 0 1px 0 rgba(255,255,255,.04);
      font: 600 12px/1 var(--font); white-space: nowrap;
      transition: transform .16s ease, box-shadow .16s ease, background .16s ease;
    }
    .chip:hover { transform: translateY(-1px); box-shadow: 0 5px 16px rgba(0,0,0,.2); }
    .chip:active { transform: translateY(0); }
    .chip:focus-visible { outline: 2px solid var(--chip-color); outline-offset: 2px; }
    .chip-icon { width: 24px; height: 14px; color: var(--chip-color); flex: 0 0 auto; overflow: visible; }
    .chip-label { overflow: hidden; text-overflow: ellipsis; color: var(--text); font-weight: 600; }
    .chip-caret { color: var(--muted); font-size: 10px; }

    /* Popover */
    .popover {
      position: absolute; z-index: 50; top: calc(100% + 8px); right: 0;
      width: min(760px, calc(100vw - 24px)); max-height: min(76vh, 680px); overflow: auto;
      padding: 14px; border-radius: 14px;
      background: var(--surface); border: 1px solid var(--border);
      box-shadow: 0 16px 48px rgba(0,0,0,.34), 0 2px 10px rgba(0,0,0,.2);
      text-align: left; white-space: normal;
    }
    .popover.above { top: auto; bottom: calc(100% + 8px); }

    .pop-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
    .pop-title { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; min-width: 0; }
    .title-main { font-size: 14px; font-weight: 800; letter-spacing: .2px; }
    .pill {
      font-size: 10px; font-weight: 700; padding: 2px 8px; border-radius: 999px;
      border: 1px solid var(--border); color: var(--muted); text-transform: lowercase;
    }
    .pill.subtle { font-weight: 600; }
    .icon-btn {
      display: inline-grid; place-items: center; width: 28px; height: 28px; flex: 0 0 auto;
      border-radius: 8px; border: 1px solid var(--border); background: var(--surface2);
      color: var(--muted); font: 700 17px/1 var(--font); cursor: pointer;
    }
    .icon-btn:hover { color: var(--text); }

    .gauges { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; margin-top: 12px; }
    .gauge-card {
      background: var(--surface2); border: 1px solid var(--border); border-radius: 10px;
      padding: 10px; min-width: 0;
    }
    .gauge-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 8px; }
    .gauge-title { font-size: 12px; font-weight: 800; }
    .gauge-sub { font-size: 10px; color: var(--muted); margin-top: 1px; }
    .gauge { display: block; width: 100%; max-width: 250px; margin: 0 auto; }
    .gauge-center { text-align: center; margin-top: -8px; }
    .gauge-big { font-size: 24px; font-weight: 850; font-variant-numeric: tabular-nums; letter-spacing: -.4px; }
    .gauge-cap { font-size: 10px; color: var(--muted); text-transform: uppercase; letter-spacing: .5px; }

    .legend { display: grid; gap: 4px; font-size: 10px; color: var(--muted); margin-top: 6px; }
    .legend-row { display: flex; align-items: center; gap: 6px; }
    .dot { width: 9px; height: 9px; border-radius: 50%; flex: 0 0 auto; }
    .dot.ghost { background: transparent; border: 2px solid var(--muted); }
    .dot.muted-dot { background: #64748b; }
    .dot.agy-dot { background: var(--green); }
    .dot.oc-dot { background: var(--teal); }

    .mini-stats, .breakdown {
      display: grid; grid-template-columns: repeat(3, minmax(0,1fr)); gap: 4px; margin-top: 8px;
    }
    .breakdown { grid-template-columns: repeat(3, minmax(0,1fr)); }
    .mini-stats > div, .breakdown > div {
      display: flex; flex-direction: column; gap: 1px; min-width: 0;
      background: rgba(127,127,127,.07); border-radius: 6px; padding: 5px 6px;
    }
    .k { font-size: 9px; color: var(--muted); text-transform: uppercase; letter-spacing: .35px; }
    .v { font-size: 11px; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

    .models { margin-top: 8px; }
    .models-title { font-size: 9px; color: var(--muted); text-transform: uppercase; letter-spacing: .4px; margin-bottom: 3px; }
    .models-list { display: grid; gap: 3px; font-size: 10px; }
    .model-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
    .model-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

    .offload {
      margin-top: 10px; padding: 10px; border-radius: 10px;
      background: var(--surface2); border: 1px solid var(--border);
    }
    .offload-head { display: flex; justify-content: space-between; align-items: baseline; font-size: 11px; font-weight: 700; }
    .bar { display: flex; height: 9px; margin: 7px 0 5px; border-radius: 999px; overflow: hidden; background: rgba(127,127,127,.18); }
    .bar-seg { height: 100%; transition: width .7s cubic-bezier(.22,1,.36,1); }
    .bar-seg.agy { background: linear-gradient(90deg, #10b981, #34d399); }
    .bar-seg.oc { background: linear-gradient(90deg, #0ea5e9, #14b8a6); }
    .offload-legend { display: flex; flex-wrap: wrap; gap: 5px 14px; align-items: center; font-size: 10px; color: var(--muted); }
    .offload-legend span { display: inline-flex; align-items: center; gap: 5px; }

    .settings {
      display: grid; grid-template-columns: repeat(5, minmax(0,1fr)); gap: 8px;
      margin-top: 10px; padding: 10px; border-radius: 10px;
      background: var(--surface2); border: 1px solid var(--border);
    }
    .field { display: grid; gap: 3px; font-size: 9px; color: var(--muted); text-transform: uppercase; letter-spacing: .35px; min-width: 0; }
    .field.actions { text-transform: none; }
    select, input[type="number"] {
      width: 100%; min-width: 0; font: 600 11px/1.2 var(--font); color: var(--text);
      background: var(--surface); border: 1px solid var(--border); border-radius: 6px; padding: 6px 7px;
    }
    select:focus-visible, input:focus-visible { outline: 2px solid #60a5fa55; outline-offset: 1px; }
    button {
      font: 700 11px/1 var(--font); color: var(--text); background: var(--surface);
      border: 1px solid var(--border); border-radius: 6px; padding: 7px 10px; cursor: pointer;
      white-space: nowrap;
    }
    button:hover { filter: brightness(1.1); }
    button.primary { background: rgba(31,111,235,.22); border-color: rgba(56,139,253,.5); }

    .status { min-height: 15px; margin-top: 6px; font-size: 10px; color: var(--muted); }
    .footnote { margin-top: 2px; font-size: 9.5px; color: var(--muted); }

    @media (max-width: 680px) {
      .gauges { grid-template-columns: 1fr; }
      .settings { grid-template-columns: repeat(2, minmax(0,1fr)); }
      .field.actions { grid-column: 1 / -1; }
    }
  </style>
</head>
<body>
  <div id="root"></div>
  <script>${js}</script>
</body>
</html>
`;

writeFileSync(resolve(dist, "gauge.html"), html, "utf8");
console.log("Built ui/dist/gauge.html (" + html.length + " bytes)");
