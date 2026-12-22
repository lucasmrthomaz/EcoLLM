import { build } from "esbuild";
import { mkdirSync, writeFileSync } from "fs";
import { dirname, resolve } from "path";
import { fileURLToPath } from "url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = __dirname;
const dist = resolve(root, "dist");
const extOut = resolve(root, "..", "ide-extension", "src", "cockpitHtml.ts");

mkdirSync(dist, { recursive: true });

const sharedCss = `
    :root {
      color-scheme: light dark;
      --bg: var(--color-background-primary, var(--vscode-editor-background, #0b1020));
      --surface: var(--color-background-secondary, var(--vscode-sideBar-background, #141b2d));
      --surface2: var(--color-background-tertiary, var(--vscode-editorWidget-background, #1b2540));
      --text: var(--color-text-primary, var(--vscode-editor-foreground, #e8eefc));
      --muted: var(--color-text-secondary, var(--vscode-descriptionForeground, #a9b7d0));
      --border: var(--color-border-primary, var(--vscode-panel-border, rgba(148,163,184,.22)));
      --green: #10b981;
      --amber: #f59e0b;
      --red: #ef4444;
      --teal: #14b8a6;
      --blue: #3b82f6;
      --radius: var(--border-radius-md, 12px);
      --font: var(--font-sans, var(--vscode-font-family, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif));
      --mono: var(--font-mono, var(--vscode-editor-font-family, ui-monospace, SFMono-Regular, Consolas, monospace));
    }
    * { box-sizing: border-box; }
    [hidden] { display: none !important; }
    html, body { margin: 0; padding: 0; background: transparent; }
    body {
      padding: 6px; font-family: var(--font); color: var(--text); line-height: 1.35;
      -webkit-font-smoothing: antialiased;
    }
    .ec-gauge { display: inline-block; position: relative; max-width: 100%; }
    .ec-panel { max-width: 820px; margin: 0 auto; padding: 12px; border-radius: 14px; background: var(--surface); border: 1px solid var(--border); }
    .chip-wrap { position: relative; display: inline-block; max-width: 100%; }
    .mono { font-family: var(--mono); font-variant-numeric: tabular-nums; }
    .muted { color: var(--muted); }
    .row { display: flex; gap: 6px; align-items: center; }
    .row.wrap { flex-wrap: wrap; }

    .chip {
      --chip-color: var(--green);
      display: inline-flex; align-items: center; gap: 8px; height: 40px; max-width: 100%;
      padding: 0 12px 0 10px; border-radius: 999px; cursor: pointer;
      color: var(--text); background: var(--surface);
      border: 1px solid var(--chip-color);
      box-shadow: 0 2px 10px rgba(0,0,0,.14);
      font: 600 12px/1 var(--font); white-space: nowrap;
      transition: transform .16s ease, box-shadow .16s ease;
    }
    .chip:hover { transform: translateY(-1px); box-shadow: 0 5px 16px rgba(0,0,0,.2); }
    .chip-icon { width: 24px; height: 14px; color: var(--chip-color); flex: 0 0 auto; overflow: visible; }
    .chip-label { overflow: hidden; text-overflow: ellipsis; color: var(--text); font-weight: 600; }
    .chip-caret { color: var(--muted); font-size: 10px; }

    .popover {
      position: absolute; z-index: 50; top: calc(100% + 8px); right: 0;
      width: min(780px, calc(100vw - 24px)); max-height: min(78vh, 720px); overflow: auto;
      padding: 14px; border-radius: 14px;
      background: var(--surface); border: 1px solid var(--border);
      box-shadow: 0 16px 48px rgba(0,0,0,.34);
      text-align: left; white-space: normal;
    }
    .pop-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
    .pop-title { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; min-width: 0; }
    .title-main { font-size: 14px; font-weight: 800; letter-spacing: .2px; }
    .pill {
      font-size: 10px; font-weight: 700; padding: 2px 8px; border-radius: 999px;
      border: 1px solid var(--border); color: var(--muted); text-transform: lowercase;
    }
    .pill.subtle { font-weight: 600; }
    .icon-btn {
      display: inline-grid; place-items: center; width: 28px; height: 28px; flex: 0 0 auto;
      border-radius: 8px; border: 1px solid var(--border); background: var(--surface2);
      color: var(--muted); font: 700 15px/1 var(--font); cursor: pointer;
    }
    .icon-btn:hover { color: var(--text); }

    .banner {
      display: flex; align-items: center; justify-content: space-between; gap: 10px;
      margin-top: 10px; padding: 8px 10px; border-radius: 10px;
      background: rgba(239, 68, 68, .14); border: 1px solid rgba(239, 68, 68, .45);
      font-size: 11px;
    }
    .banner-text { min-width: 0; }

    .tabs { display: flex; gap: 6px; margin-top: 10px; border-bottom: 1px solid var(--border); padding-bottom: 6px; }
    .tab {
      background: transparent; border: 1px solid transparent; border-radius: 8px;
      padding: 5px 10px; font: 700 11px/1 var(--font); color: var(--muted); cursor: pointer;
    }
    .tab.active { color: var(--text); background: var(--surface2); border-color: var(--border); }

    .gauges { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; margin-top: 10px; }
    .gauge-card, .card-block, .spark-card {
      background: var(--surface2); border: 1px solid var(--border); border-radius: 10px;
      padding: 10px; min-width: 0;
    }
    .card-block, .spark-card { margin-top: 10px; }
    .block-title { font-size: 11px; font-weight: 800; margin-bottom: 8px; }
    .gauge-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 8px; }
    .gauge-title { font-size: 12px; font-weight: 800; }
    .gauge-sub { font-size: 10px; color: var(--muted); margin-top: 1px; }
    .gauge { display: block; width: 100%; max-width: 240px; margin: 0 auto; }
    .gauge-center { text-align: center; margin-top: -8px; }
    .gauge-big { font-size: 24px; font-weight: 850; font-variant-numeric: tabular-nums; letter-spacing: -.4px; }
    .gauge-cap { font-size: 10px; color: var(--muted); text-transform: uppercase; letter-spacing: .5px; }

    .mini-stats, .breakdown {
      display: grid; grid-template-columns: repeat(3, minmax(0,1fr)); gap: 4px; margin-top: 7px;
    }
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
    .dot { width: 9px; height: 9px; border-radius: 50%; flex: 0 0 auto; }
    .dot.agy-dot { background: var(--green); }
    .dot.oc-dot { background: var(--teal); }

    .spark-bars { display: grid; grid-template-columns: repeat(10, minmax(0,1fr)); gap: 4px; align-items: end; margin-top: 8px; min-height: 62px; }
    .spark-col { display: flex; flex-direction: column; align-items: center; gap: 3px; }
    .spark-pair { display: flex; align-items: flex-end; gap: 2px; height: 46px; }
    .spark-b { width: 7px; border-radius: 3px 3px 0 0; }
    .spark-b.agy { background: var(--green); }
    .spark-b.sav { background: var(--blue); }
    .spark-lbl { font-size: 8.5px; color: var(--muted); }

    .filter-list, .recent-list { display: grid; gap: 7px; }
    .filter-row { display: grid; gap: 3px; font-size: 10.5px; }
    .filter-meta { display: flex; justify-content: space-between; gap: 8px; }
    .filter-bar { height: 6px; border-radius: 999px; background: rgba(127,127,127,.18); overflow: hidden; }
    .filter-fill { height: 100%; background: linear-gradient(90deg, #10b981, #14b8a6); }
    .recent-row { display: flex; align-items: center; gap: 8px; font-size: 10.5px; }
    .recent-cmd { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text); }

    .settings {
      display: grid; grid-template-columns: repeat(2, minmax(0,1fr)); gap: 10px;
      margin-top: 10px; padding: 10px; border-radius: 10px;
      background: var(--surface2); border: 1px solid var(--border);
    }
    .field { display: grid; gap: 4px; font-size: 9.5px; color: var(--muted); text-transform: uppercase; letter-spacing: .35px; min-width: 0; }
    .field.actions { grid-column: 1 / -1; text-transform: none; }
    select, input[type="number"] {
      width: 100%; min-width: 0; font: 600 11px/1.2 var(--font); color: var(--text);
      background: var(--surface); border: 1px solid var(--border); border-radius: 6px; padding: 6px 7px;
    }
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
    }
`;

const mcpResult = await build({
  entryPoints: [resolve(root, "src/main.ts")],
  bundle: true,
  minify: true,
  format: "iife",
  target: ["es2020"],
  write: false,
  platform: "browser",
});

const webviewResult = await build({
  entryPoints: [resolve(root, "src/webview.ts")],
  bundle: true,
  minify: true,
  format: "iife",
  target: ["es2020"],
  write: false,
  platform: "browser",
});

const mcpJs = mcpResult.outputFiles[0].text;
const webviewJs = webviewResult.outputFiles[0].text;

const mcpHtml = `<!doctype html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta name="color-scheme" content="light dark" />
  <title>EcoLLM Quota Gauge</title>
  <style>${sharedCss}</style>
</head>
<body>
  <div id="root"></div>
  <script>${mcpJs}</script>
</body>
</html>
`;

writeFileSync(resolve(dist, "gauge.html"), mcpHtml, "utf8");
console.log("Built ui/dist/gauge.html (" + mcpHtml.length + " bytes)");

const tsModule = `// AUTO-GENERATED by ui/build.mjs — DO NOT EDIT DIRECTLY.
// Shared Cockpit UI bundle used by both the MCP App and the Antigravity IDE Extension.

const SHARED_CSS = ${JSON.stringify(sharedCss)};
const WEBVIEW_JS = ${JSON.stringify(webviewJs)};

export function buildCockpitWebviewHtml(nonce: string, cspSource: string): string {
  return \`<!doctype html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src \${cspSource} 'unsafe-inline'; script-src 'nonce-\${nonce}';" />
  <title>EcoLLM Cockpit</title>
  <style>\${SHARED_CSS}</style>
</head>
<body>
  <div id="root"></div>
  <script nonce="\${nonce}">\${WEBVIEW_JS}</script>
</body>
</html>\`;
}
`;

writeFileSync(extOut, tsModule, "utf8");
console.log("Generated ide-extension/src/cockpitHtml.ts (" + tsModule.length + " bytes)");
