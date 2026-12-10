import { build } from "esbuild";
import { mkdirSync, readFileSync, writeFileSync } from "fs";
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
  <title>EcoLLM Quota Gauge</title>
  <style>
    :root {
      color-scheme: light dark;
      --bg: var(--color-background-primary, #0b1020);
      --surface: var(--color-background-secondary, #141b2d);
      --surface2: var(--color-background-tertiary, #1b2540);
      --text: var(--color-text-primary, #e8eefc);
      --muted: var(--color-text-secondary, #a9b7d0);
      --border: var(--color-border-primary, rgba(255,255,255,0.12));
      --green: #10b981;
      --amber: #f59e0b;
      --red: #ef4444;
      --radius: var(--border-radius-md, 10px);
      --font: var(--font-sans, system-ui, -apple-system, Segoe UI, Roboto, sans-serif);
      --mono: var(--font-mono, ui-monospace, SFMono-Regular, Consolas, monospace);
    }
    * { box-sizing: border-box; }
    body {
      margin: 0; padding: 14px; font-family: var(--font); color: var(--text); background: transparent;
      line-height: 1.35;
    }
    .app { max-width: 760px; margin: 0 auto; display: grid; gap: 12px; }
    .card {
      background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius);
      padding: 14px;
    }
    .header { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; flex-wrap: wrap; }
    .title { font-size: 15px; font-weight: 700; letter-spacing: .2px; display:flex; align-items:center; gap:8px; }
    .badge { font-size: 11px; padding: 2px 8px; border-radius: 999px; border: 1px solid var(--border); color: var(--muted); }
    .badge.live { color: #34d399; border-color: rgba(52,211,153,.35); }
    .muted { color: var(--muted); font-size: 12px; }
    .gauge-wrap { display: grid; grid-template-columns: minmax(220px, 340px) 1fr; gap: 12px; align-items: center; }
    @media (max-width: 700px) { .gauge-wrap { grid-template-columns: 1fr; } }
    .gauge { width: 100%; max-width: 340px; margin: 0 auto; display:block; }
    .gauge-center { text-align: center; margin-top: -10px; }
    .big { font-size: 28px; font-weight: 800; font-variant-numeric: tabular-nums; }
    .zone-label { font-size: 12px; font-weight: 700; text-transform: uppercase; letter-spacing: .6px; margin-top: 2px; }
    .legend { display: grid; gap: 6px; font-size: 12px; color: var(--muted); }
    .legend-row { display:flex; align-items:center; gap:8px; }
    .dot { width:10px; height:10px; border-radius: 50%; flex: 0 0 auto; }
    .dot.ghost { background: transparent; border: 2px solid var(--muted); }
    .kpis { display: grid; grid-template-columns: repeat(4, minmax(0,1fr)); gap: 10px; }
    @media (max-width: 700px) { .kpis { grid-template-columns: repeat(2, minmax(0,1fr)); } }
    .kpi { background: var(--surface2); border: 1px solid var(--border); border-radius: 8px; padding: 10px; min-width:0; }
    .kpi-label { font-size: 11px; color: var(--muted); margin-bottom: 4px; }
    .kpi-value { font-size: 18px; font-weight: 750; font-variant-numeric: tabular-nums; white-space: nowrap; }
    .kpi-sub { font-size: 10px; color: var(--muted); margin-top: 3px; }
    .controls { display:flex; flex-wrap:wrap; gap: 10px 14px; align-items: end; }
    .control { display:grid; gap:4px; font-size: 11px; color: var(--muted); }
    select, input[type="number"], button {
      font: inherit; font-size: 12px; color: var(--text); background: var(--surface2);
      border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px;
    }
    input[type="number"] { width: 120px; }
    button { cursor: pointer; font-weight: 600; }
    button:hover { filter: brightness(1.08); }
    button.primary { background: #1f6feb33; border-color: #388bfd66; }
    .row { display:flex; gap:8px; align-items:center; }
    .footer { font-size: 10px; color: var(--muted); display:flex; justify-content:space-between; gap:10px; flex-wrap:wrap; }
    .mono { font-family: var(--mono); }
    .status { font-size: 11px; color: var(--muted); min-height: 16px; }
  </style>
</head>
<body>
  <div class="app">
    <div class="card">
      <div class="header">
        <div class="title">EcoLLM Quota Gauge <span id="liveBadge" class="badge live">AO VIVO</span></div>
        <div id="profileBadge" class="badge">perfil: -</div>
      </div>
      <div class="gauge-wrap">
        <div>
          <svg class="gauge" viewBox="0 0 220 130" aria-label="Gauge de quota">
            <defs>
              <filter id="glow"><feGaussianBlur stdDeviation="1.5" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
            </defs>
            <!-- background arc -->
            <path id="arcBg" d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="rgba(127,127,127,0.2)" stroke-width="14" stroke-linecap="round"/>
            <!-- used fill arc -->
            <path id="arcFill" d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="var(--green)" stroke-width="14" stroke-linecap="round" stroke-dasharray="0 999" filter="url(#glow)"/>
            <!-- without-ecollm ghost marker -->
            <g id="ghostMarker">
              <circle id="ghostDot" cx="20" cy="110" r="4.5" fill="none" stroke="var(--muted)" stroke-width="2"/>
            </g>
            <!-- needle -->
            <g id="needle" style="transform-origin:110px 110px; transform: rotate(-90deg); transition: transform 700ms cubic-bezier(.22,1,.36,1);">
              <line x1="110" y1="110" x2="110" y2="32" stroke="var(--text)" stroke-width="2.5" stroke-linecap="round"/>
              <circle cx="110" cy="110" r="5" fill="var(--text)"/>
              <circle cx="110" cy="110" r="2.5" fill="var(--surface)"/>
            </g>
            <!-- ticks -->
            <g fill="var(--muted)" font-size="7" text-anchor="middle" font-family="system-ui,sans-serif">
              <text x="20" y="125">0%</text>
              <text x="110" y="18">50%</text>
              <text x="200" y="125">100%</text>
            </g>
          </svg>
          <div class="gauge-center">
            <div id="remainingValue" class="big">--%</div>
            <div id="zoneLabel" class="zone-label muted">quota restante</div>
          </div>
        </div>
        <div class="legend">
          <div class="legend-row"><span id="dotUsed" class="dot" style="background:var(--green)"></span><span><strong>Com EcoLLM (uso real):</strong> <span id="usedPctLabel" class="mono">--%</span></span></div>
          <div class="legend-row"><span class="dot ghost"></span><span><strong>Sem EcoLLM (estimado):</strong> <span id="withoutPctLabel" class="mono">--%</span></span></div>
          <div class="legend-row"><span class="dot" style="background:#64748b"></span><span>Quota diária configurada: <span id="quotaLabel" class="mono">--</span> tokens</span></div>
          <div class="muted" id="ocStatus" style="margin-top:6px;">OpenCode: --</div>
          <div class="muted" id="updatedAt">Atualizado: --</div>
        </div>
      </div>
    </div>

    <div class="kpis">
      <div class="kpi">
        <div class="kpi-label">Quota restante</div>
        <div id="kpiRemaining" class="kpi-value">--%</div>
        <div id="kpiRemainingSub" class="kpi-sub">do orçamento diário</div>
      </div>
      <div class="kpi">
        <div class="kpi-label">Economizado hoje</div>
        <div id="kpiSavedToday" class="kpi-value">--</div>
        <div id="kpiSavedSplit" class="kpi-sub">terminal + OpenCode</div>
      </div>
      <div class="kpi">
        <div class="kpi-label">Autonomia extra</div>
        <div id="kpiAuto" class="kpi-value">--</div>
        <div class="kpi-sub">multiplicador real (hoje)</div>
      </div>
      <div class="kpi">
        <div class="kpi-label">Total histórico</div>
        <div id="kpiAllTime" class="kpi-value">--</div>
        <div id="kpiAllTimeSub" class="kpi-sub">tokens economizados</div>
      </div>
    </div>

    <div class="card">
      <div class="controls">
        <label class="control">Perfil
          <select id="profileSelect">
            <option value="balanced">balanced</option>
            <option value="aggressive">aggressive</option>
            <option value="passthrough">passthrough</option>
          </select>
        </label>
        <label class="control">OpenCode overlay
          <select id="ocSelect">
            <option value="true">ligado</option>
            <option value="false">desligado</option>
          </select>
        </label>
        <label class="control">Quota diária (tokens)
          <div class="row">
            <input id="quotaInput" type="number" min="1000" step="1000" />
            <button id="applyQuotaBtn" class="primary">Aplicar</button>
          </div>
        </label>
        <div class="control" style="margin-left:auto;">
          <span>&nbsp;</span>
          <button id="refreshBtn">Atualizar</button>
        </div>
      </div>
      <div id="status" class="status"></div>
      <div class="footer">
        <span>Quota estimada local (configurável) vs. tokens economizados em tempo real. Nenhuma chamada de modelo para renderizar/atualizar.</span>
        <span class="mono" id="runInfo">runs OpenCode hoje: --</span>
      </div>
    </div>
  </div>
  <script>${js}</script>
</body>
</html>
`;

writeFileSync(resolve(dist, "gauge.html"), html, "utf8");
console.log("Built ui/dist/gauge.html (" + html.length + " bytes)");
