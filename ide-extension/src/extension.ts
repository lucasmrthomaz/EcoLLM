import * as vscode from "vscode";
import { execFile, ExecFileException } from "child_process";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";

type OpenCodeModelUsage = {
  id: string;
  provider_id: string;
  steps: number;
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  cost: number;
};

type OpenCodeTodayStats = {
  available: boolean;
  sessions: number;
  prompts: number;
  steps: number;
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  total_active_tokens: number;
  cost: number;
  models: OpenCodeModelUsage[];
};

type GaugeSnapshot = {
  daily_quota_tokens: number;
  antigravity_transcript_tokens_today: number;
  antigravity_conversations_today: number;
  today_antigravity_used_tokens: number;
  today_without_ecollm_tokens: number;
  today_saved_tokens: number;
  today_terminal_saved_tokens: number;
  today_opencode_saved_tokens: number;
  today_opencode_runs: number;
  used_percent: number;
  without_ecollm_percent: number;
  remaining_percent: number;
  zone: string;
  opencode_daily_quota_tokens: number;
  opencode_stats: OpenCodeTodayStats;
  opencode_used_percent: number | null;
  opencode_remaining_percent: number | null;
  opencode_zone: string;
  agy_window_hours?: number;
  oc_window_hours?: number;
  agy_resets_in?: string | null;
  oc_resets_in?: string | null;
  combined_total_tokens: number;
  opencode_offload_percent: number;
  autonomy_multiplier: number;
  all_time_saved_tokens: number;
  all_time_raw_tokens: number;
  all_time_saved_percent: number;
  profile: string;
  opencode_enabled: boolean;
  opencode_installed: boolean;
  opencode_version: string | null;
};

let statusItem: vscode.StatusBarItem;
let timer: NodeJS.Timeout | undefined;
let lastSnapshot: GaugeSnapshot | undefined;
let lastError: string | undefined;
let polling = false;
let panel: vscode.WebviewPanel | undefined;

export function activate(context: vscode.ExtensionContext): void {
  statusItem = vscode.window.createStatusBarItem("ecollm.gauge", vscode.StatusBarAlignment.Right, 1000);
  statusItem.name = "EcoLLM Gauge";
  statusItem.command = "ecollm.gauge.menu";
  statusItem.text = "$(dashboard) EcoLLM …";
  statusItem.tooltip = "EcoLLM Gauge: carregando...";
  statusItem.show();
  context.subscriptions.push(statusItem);

  context.subscriptions.push(
    vscode.commands.registerCommand("ecollm.gauge.refresh", async () => {
      await pollOnce();
    }),
    vscode.commands.registerCommand("ecollm.gauge.menu", async () => {
      await showMenu();
    }),
    vscode.commands.registerCommand("ecollm.gauge.openPanel", async () => {
      openPanel(context);
    }),
  );

  context.subscriptions.push(
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("ecollm.gauge.refreshIntervalSeconds")) {
        restartTimer();
      }
      if (e.affectsConfiguration("ecollm.gauge.binaryPath")) {
        void pollOnce();
      }
    }),
  );

  restartTimer();
  void pollOnce();
}

export function deactivate(): void {
  if (timer) {
    clearInterval(timer);
    timer = undefined;
  }
  panel?.dispose();
}

function restartTimer(): void {
  if (timer) {
    clearInterval(timer);
    timer = undefined;
  }
  const cfg = vscode.workspace.getConfiguration("ecollm.gauge");
  const seconds = Math.max(5, Number(cfg.get<number>("refreshIntervalSeconds") ?? 15));
  timer = setInterval(() => {
    void pollOnce();
  }, seconds * 1000);
}

function resolveBinary(): string {
  const cfg = vscode.workspace.getConfiguration("ecollm.gauge");
  const configured = (cfg.get<string>("binaryPath") ?? "").trim();
  if (configured) {
    return configured;
  }
  const exe = process.platform === "win32" ? "ecollm.exe" : "ecollm";
  const defaultPath = path.join(os.homedir(), ".gemini", "config", "plugins", "ecollm", "bin", exe);
  try {
    if (fs.existsSync(defaultPath)) {
      return defaultPath;
    }
  } catch {
    // ignore and fall back to PATH
  }
  return "ecollm";
}

function execFileText(bin: string, args: string[], timeoutMs = 20000): Promise<{ stdout: string; stderr: string }> {
  return new Promise((resolve, reject) => {
    execFile(
      bin,
      args,
      { timeout: timeoutMs, windowsHide: true, maxBuffer: 4 * 1024 * 1024 },
      (error: ExecFileException | null, stdout: string, stderr: string) => {
        if (error) {
          const msg = (stderr || stdout || error.message || String(error)).toString().trim();
          reject(new Error(msg || `failed to run ${bin}`));
          return;
        }
        resolve({ stdout: stdout.toString(), stderr: stderr.toString() });
      },
    );
  });
}

async function pollOnce(): Promise<void> {
  if (polling) {
    return;
  }
  polling = true;
  try {
    const bin = resolveBinary();
    const { stdout } = await execFileText(bin, ["gauge", "--json"], 20000);
    const parsed = JSON.parse(stdout) as GaugeSnapshot;
    if (!parsed || typeof parsed !== "object" || typeof parsed.daily_quota_tokens !== "number") {
      throw new Error("invalid gauge JSON");
    }
    lastSnapshot = parsed;
    lastError = undefined;
    renderStatus(parsed);
    postToPanel(parsed, undefined);
  } catch (err: any) {
    lastError = err?.message ? String(err.message) : String(err);
    renderError(lastError);
    postToPanel(lastSnapshot, lastError);
  } finally {
    polling = false;
  }
}

function fmtTokens(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "--";
  const abs = Math.abs(n);
  if (abs >= 1_000_000) return (n / 1_000_000).toFixed(1) + "M";
  if (abs >= 10_000) return (n / 1000).toFixed(1) + "k";
  if (abs >= 1_000) return (n / 1000).toFixed(2) + "k";
  return Math.round(n).toString();
}

function fmtPct(n: number | null | undefined, digits = 0): string {
  if (n == null || !Number.isFinite(n)) return "--%";
  const factor = Math.pow(10, digits);
  return (Math.round(n * factor) / factor).toFixed(digits) + "%";
}

function zoneEmoji(zone: string): string {
  if (zone === "amber") return "🟡";
  if (zone === "red") return "🔴";
  if (zone === "free") return "🟦";
  return "🟢";
}

function bar(pct: number, width = 10): string {
  const clamped = Math.max(0, Math.min(100, pct));
  const filled = Math.round((clamped / 100) * width);
  return "▓".repeat(filled) + "░".repeat(Math.max(0, width - filled));
}

function renderStatus(s: GaugeSnapshot): void {
  const rem = Math.round(s.remaining_percent ?? 0);
  const off = Math.round(s.opencode_offload_percent ?? 0);
  statusItem.text = `$(dashboard) AGY ${rem}% · OC ${off}% · +${fmtTokens(s.today_saved_tokens)}`;

  if (s.zone === "amber") {
    statusItem.color = undefined;
    statusItem.backgroundColor = new vscode.ThemeColor("statusBarItem.warningBackground");
  } else if (s.zone === "red") {
    statusItem.color = undefined;
    statusItem.backgroundColor = new vscode.ThemeColor("statusBarItem.errorBackground");
  } else {
    statusItem.color = "#10b981";
    statusItem.backgroundColor = undefined;
  }

  statusItem.tooltip = buildTooltip(s, undefined);
}

function renderError(message: string): void {
  statusItem.text = "$(dashboard) EcoLLM ?";
  statusItem.color = undefined;
  statusItem.backgroundColor = undefined;
  statusItem.tooltip = buildTooltip(lastSnapshot, message);
}

function mdEscape(s: string): string {
  return s.replace(/[\\`*_{}\[\]()#+\-.!|<>]/g, "\\$&");
}

function buildTooltip(s: GaugeSnapshot | undefined, err: string | undefined): vscode.MarkdownString {
  const md = new vscode.MarkdownString(undefined, true);
  md.isTrusted = true;
  md.supportThemeIcons = true;
  md.supportHtml = true;

  md.appendMarkdown("**EcoLLM Gauge**\n\n");

  if (err) {
    md.appendMarkdown(`$(warning) Erro ao ler \`ecollm gauge --json\`: ${mdEscape(err)}\n\n`);
    md.appendMarkdown("Rode `ecollm init` para instalar/configurar o EcoLLM, ou ajuste `ecollm.gauge.binaryPath`.\n\n");
  }

  if (!s) {
    md.appendMarkdown("_Sem snapshot ainda._\n\n");
    md.appendMarkdown("[$(refresh) Atualizar](command:ecollm.gauge.refresh)");
    return md;
  }

  const agyZone = s.zone;
  const ocZone = s.opencode_zone;
  const oc = s.opencode_stats || ({} as OpenCodeTodayStats);

  // Antigravity
  md.appendMarkdown(`**Antigravity** ${zoneEmoji(agyZone)} ${mdEscape(agyZone)}\n\n`);
  md.appendMarkdown(`\`${bar(s.used_percent)}\` ${fmtPct(s.used_percent, 1)} usado\n\n`);
  const agyRenew = s.agy_resets_in
    ? ` · Renova em ${s.agy_resets_in} (janela ${s.agy_window_hours ?? 5}h)`
    : "";
  md.appendMarkdown(
    `- Usado hoje: **${fmtTokens(s.today_antigravity_used_tokens)}** / ${fmtTokens(s.daily_quota_tokens)} (${fmtPct(s.remaining_percent, 1)} restante)${agyRenew}\n`,
  );
  md.appendMarkdown(`- Economizado hoje: **${fmtTokens(s.today_saved_tokens)}** (terminal ${fmtTokens(s.today_terminal_saved_tokens)} + OpenCode ${fmtTokens(s.today_opencode_saved_tokens)})\n`);
  md.appendMarkdown(`- Transcripts AGY: ${fmtTokens(s.antigravity_transcript_tokens_today)} · conversas: ${s.antigravity_conversations_today}\n\n`);

  // OpenCode
  const ocLabel = !s.opencode_daily_quota_tokens ? "Free / sem teto" : `${fmtPct(s.opencode_used_percent, 1)} usado`;
  md.appendMarkdown(`**OpenCode** ${zoneEmoji(ocZone)} ${mdEscape(ocZone)} · ${mdEscape(ocLabel)}\n\n`);
  if (s.opencode_daily_quota_tokens > 0) {
    md.appendMarkdown(`\`${bar(s.opencode_used_percent ?? 0)}\` ${fmtTokens(oc.total_active_tokens ?? 0)} / ${fmtTokens(s.opencode_daily_quota_tokens)}\n\n`);
  } else {
    md.appendMarkdown(`Ativos hoje: **${fmtTokens(oc.total_active_tokens ?? 0)}** tokens (sem teto configurado)\n\n`);
  }
  md.appendMarkdown(
    `- Input ${fmtTokens(oc.input_tokens ?? 0)} · Output ${fmtTokens(oc.output_tokens ?? 0)} · Reasoning ${fmtTokens(oc.reasoning_tokens ?? 0)}\n`,
  );
  md.appendMarkdown(`- Cache read ${fmtTokens(oc.cache_read_tokens ?? 0)} · Steps ${oc.steps ?? 0} · Cost $${Number(oc.cost ?? 0).toFixed(4)}\n`);
  if (s.oc_resets_in) {
    md.appendMarkdown(`- Renova em ${s.oc_resets_in} (janela ${s.oc_window_hours ?? 5}h)\n`);
  }

  const topModels = (oc.models || [])
    .slice()
    .sort((a, b) => (b.input_tokens + b.output_tokens + b.reasoning_tokens) - (a.input_tokens + a.output_tokens + a.reasoning_tokens))
    .slice(0, 3);
  if (topModels.length > 0) {
    md.appendMarkdown(`- Modelos: ${topModels
      .map((m) => {
        const name = [m.provider_id, m.id].filter(Boolean).join("/") || "modelo";
        const active = (m.input_tokens || 0) + (m.output_tokens || 0) + (m.reasoning_tokens || 0);
        return `${mdEscape(name)} (${fmtTokens(active)})`;
      })
      .join(", ")}\n`);
  }
  md.appendMarkdown("\n");

  // Combined
  md.appendMarkdown(`**Combinado**\n\n`);
  md.appendMarkdown(`\`${bar(s.opencode_offload_percent)}\` offload OpenCode ${fmtPct(s.opencode_offload_percent, 1)}\n\n`);
  md.appendMarkdown(
    `- Autonomia: **${Number(s.autonomy_multiplier ?? 1).toFixed(2)}x** · Perfil: ${mdEscape(s.profile)} · OpenCode: ${s.opencode_enabled ? "ON" : "OFF"}${s.opencode_installed ? "" : " (não instalado)"}\n\n`,
  );

  md.appendMarkdown("---\n\n");
  md.appendMarkdown(
    "[$(refresh) Atualizar](command:ecollm.gauge.refresh) &nbsp;·&nbsp; [$(settings-gear) Menu](command:ecollm.gauge.menu) &nbsp;·&nbsp; [$(graph) Painel](command:ecollm.gauge.openPanel)\n\n",
  );
  md.appendMarkdown("<span style=\"color:#888;\">Uso real local (transcripts AGY + opencode stats --json) vs. limites configurados.</span>");

  return md;
}

async function showMenu(): Promise<void> {
  const s = lastSnapshot;
  const picks: (vscode.QuickPickItem & { action: string })[] = [
    { label: "$(refresh) Refresh", description: "Atualizar gauge agora", action: "refresh" },
    { label: "$(symbol-enum) Switch Profile", description: `Atual: ${s?.profile ?? "?"}`, action: "profile" },
    {
      label: "$(plug) Toggle OpenCode",
      description: s ? (s.opencode_enabled ? "ON -> OFF" : "OFF -> ON") : "Alternar ON/OFF",
      action: "toggle-oc",
    },
    {
      label: "$(dashboard) Set AGY daily quota",
      description: s ? `${s.daily_quota_tokens} tokens` : undefined,
      action: "set-agy",
    },
    {
      label: "$(cloud) Set OC daily quota",
      description: s ? (s.opencode_daily_quota_tokens === 0 ? "Free (0)" : `${s.opencode_daily_quota_tokens} tokens`) : undefined,
      action: "set-oc",
    },
    {
      label: "$(history) Reiniciar janelas (5h)",
      description: "Recomeça as janelas rolling AGY e OC",
      action: "reset-windows",
    },
    { label: "$(graph) Open detailed panel", description: "Speedometers + KPIs ao vivo", action: "panel" },
  ];

  const picked = await vscode.window.showQuickPick(picks, { placeHolder: "EcoLLM Gauge" });
  if (!picked) return;

  try {
    switch (picked.action) {
      case "refresh":
        await pollOnce();
        return;
      case "profile": {
        const p = await vscode.window.showQuickPick(["balanced", "aggressive", "passthrough"], {
          placeHolder: "Select EcoLLM profile",
        });
        if (!p) return;
        await execFileText(resolveBinary(), ["mode", p], 20000);
        await pollOnce();
        return;
      }
      case "toggle-oc": {
        const next = s?.opencode_enabled ? "off" : "on";
        await execFileText(resolveBinary(), ["opencode", next], 20000);
        await pollOnce();
        return;
      }
      case "set-agy": {
        const input = await vscode.window.showInputBox({
          prompt: "Antigravity daily quota (tokens)",
          value: String(s?.daily_quota_tokens ?? 500000),
          validateInput: (v) => (/^\d+$/.test(v) && Number(v) > 0 ? undefined : "Enter a positive integer"),
        });
        if (!input) return;
        await execFileText(resolveBinary(), ["gauge", "set", "--agy-quota", String(Number(input))], 20000);
        await pollOnce();
        return;
      }
      case "set-oc": {
        const input = await vscode.window.showInputBox({
          prompt: "OpenCode daily quota (tokens). Use 0 for Free / no fixed cap.",
          value: String(s?.opencode_daily_quota_tokens ?? 0),
          validateInput: (v) => (/^\d+$/.test(v) ? undefined : "Enter a non-negative integer (0 = Free)"),
        });
        if (!input) return;
        await execFileText(resolveBinary(), ["gauge", "set", "--oc-quota", String(Number(input))], 20000);
        await pollOnce();
        return;
      }
      case "reset-windows":
        await execFileText(resolveBinary(), ["gauge", "set", "--reset-windows"], 20000);
        await pollOnce();
        return;
      case "panel":
        openPanel();
        return;
    }
  } catch (err: any) {
    const msg = err?.message ? String(err.message) : String(err);
    void vscode.window.showErrorMessage(`EcoLLM: ${msg}`);
  }
}

function openPanel(_context?: vscode.ExtensionContext): void {
  if (panel) {
    panel.reveal(vscode.ViewColumn.Beside, true);
    postToPanel(lastSnapshot, lastError);
    return;
  }
  panel = vscode.window.createWebviewPanel(
    "ecollmGaugePanel",
    "EcoLLM Gauge",
    { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true },
    { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [] },
  );
  panel.webview.html = getWebviewHtml(panel.webview);
  panel.onDidDispose(() => {
    panel = undefined;
  });
  panel.webview.onDidReceiveMessage((msg) => {
    if (!msg || typeof msg !== "object") return;
    if (msg.type === "refresh") void pollOnce();
    if (msg.type === "menu") void vscode.commands.executeCommand("ecollm.gauge.menu");
  });
  postToPanel(lastSnapshot, lastError);
}

function postToPanel(snapshot: GaugeSnapshot | undefined, err: string | undefined): void {
  if (!panel) return;
  void panel.webview.postMessage({ type: "snapshot", snapshot: snapshot ?? null, error: err ?? null });
}

function nonce(): string {
  const chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
  let out = "";
  for (let i = 0; i < 32; i++) out += chars.charAt(Math.floor(Math.random() * chars.length));
  return out;
}

function getWebviewHtml(webview: vscode.Webview): string {
  const n = nonce();
  const csp = `default-src 'none'; style-src ${webview.cspSource} 'nonce-${n}'; script-src 'nonce-${n}';`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta http-equiv="Content-Security-Policy" content="${csp}" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>EcoLLM Gauge</title>
<style nonce="${n}">
  :root {
    color-scheme: light dark;
    --bg: var(--vscode-editor-background);
    --fg: var(--vscode-editor-foreground);
    --muted: var(--vscode-descriptionForeground);
    --card: var(--vscode-editorWidget-background, var(--vscode-sideBar-background));
    --border: var(--vscode-editorWidget-border, var(--vscode-panel-border, rgba(127,127,127,.25)));
    --green: #10b981; --amber: #f59e0b; --red: #ef4444; --teal: #14b8a6;
  }
  * { box-sizing: border-box; }
  body { margin: 0; padding: 16px; font: 13px/1.4 var(--vscode-font-family, system-ui, sans-serif); color: var(--fg); background: var(--bg); }
  h1 { font-size: 15px; margin: 0 0 4px; display:flex; align-items:center; gap:8px; }
  .sub { color: var(--muted); font-size: 11px; margin-bottom: 14px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 12px; }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 12px; min-width:0; }
  .card h2 { margin: 0 0 2px; font-size: 13px; }
  .card .hint { color: var(--muted); font-size: 10px; margin-bottom: 6px; }
  .gauge-wrap { position: relative; width: 100%; max-width: 320px; margin: 0 auto; }
  svg.gauge { width: 100%; height: auto; display:block; }
  .center { text-align:center; margin-top: -10px; }
  .big { font-size: 24px; font-weight: 800; font-variant-numeric: tabular-nums; }
  .cap { font-size: 10px; color: var(--muted); text-transform: uppercase; letter-spacing: .4px; }
  .rows { display:grid; grid-template-columns: 1fr 1fr; gap: 4px 10px; margin-top: 10px; font-size: 11px; }
  .k { color: var(--muted); }
  .v { font-variant-numeric: tabular-nums; font-weight: 600; text-align:right; }
  .bar { height: 8px; border-radius: 999px; background: rgba(127,127,127,.18); overflow:hidden; display:flex; margin: 8px 0 4px; }
  .bar > div { height:100%; transition: width .5s ease; }
  .bar .agy { background: linear-gradient(90deg, #10b981, #34d399); }
  .bar .oc { background: linear-gradient(90deg, #0ea5e9, #14b8a6); }
  .legend { display:flex; gap: 12px; flex-wrap:wrap; font-size: 10px; color: var(--muted); }
  .dot { display:inline-block; width:8px; height:8px; border-radius:50%; vertical-align:middle; margin-right:4px; }
  .pill { display:inline-block; padding:1px 7px; border-radius:999px; border:1px solid var(--border); font-size:10px; color:var(--muted); }
  .actions { margin-top: 12px; display:flex; gap:8px; flex-wrap:wrap; }
  button { font: 600 11px/1 var(--vscode-font-family, system-ui); color: var(--vscode-button-secondaryForeground, var(--fg)); background: var(--vscode-button-secondaryBackground, rgba(127,127,127,.15)); border: 1px solid var(--border); border-radius: 6px; padding: 7px 10px; cursor: pointer; }
  button.primary { color: var(--vscode-button-foreground); background: var(--vscode-button-background); border-color: transparent; }
  button:hover { filter: brightness(1.1); }
  .err { color: var(--vscode-errorForeground, #f87171); font-size: 11px; margin-top: 8px; white-space: pre-wrap; }
  .foot { margin-top: 10px; font-size: 10px; color: var(--muted); }
  .mono { font-family: var(--vscode-editor-font-family, ui-monospace, monospace); }
</style>
</head>
<body>
  <h1>EcoLLM Gauge <span id="zonePill" class="pill">--</span></h1>
  <div class="sub" id="subtitle">Aguardando dados...</div>

  <div class="grid">
    <div class="card">
      <h2>Antigravity</h2>
      <div class="hint">Uso real (transcripts + ferramentas) vs. quota diária</div>
      <div class="gauge-wrap">
        <svg class="gauge" viewBox="0 0 220 130" aria-label="Antigravity gauge">
          <path d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="rgba(127,127,127,.2)" stroke-width="14" stroke-linecap="round"/>
          <path id="agyArc" d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="#10b981" stroke-width="14" stroke-linecap="round" stroke-dasharray="0 999"/>
          <g id="agyNeedle" style="transform-origin:110px 110px; transform:rotate(-90deg); transition:transform .6s cubic-bezier(.22,1,.36,1)">
            <line x1="110" y1="110" x2="110" y2="32" stroke="var(--fg)" stroke-width="2.5" stroke-linecap="round"/>
            <circle cx="110" cy="110" r="5" fill="var(--fg)"/><circle cx="110" cy="110" r="2.3" fill="var(--card)"/>
          </g>
        </svg>
      </div>
      <div class="center">
        <div id="agyBig" class="big">--%</div>
        <div class="cap">restante</div>
      </div>
      <div class="rows">
        <div class="k">Usado hoje</div><div id="agyUsed" class="v">--</div>
        <div class="k">Quota</div><div id="agyQuota" class="v">--</div>
        <div class="k">Economizado</div><div id="agySaved" class="v">--</div>
        <div class="k">Sem EcoLLM</div><div id="agyWithout" class="v">--</div>
      </div>
      <div id="agyRenew" class="foot"></div>
    </div>

    <div class="card">
      <h2>OpenCode</h2>
      <div class="hint">Uso real (opencode stats --json) vs. quota opcional</div>
      <div class="gauge-wrap">
        <svg class="gauge" viewBox="0 0 220 130" aria-label="OpenCode gauge">
          <path d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="rgba(127,127,127,.2)" stroke-width="14" stroke-linecap="round"/>
          <path id="ocArc" d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="#14b8a6" stroke-width="14" stroke-linecap="round" stroke-dasharray="0 999"/>
          <g id="ocNeedle" style="transform-origin:110px 110px; transform:rotate(-90deg); transition:transform .6s cubic-bezier(.22,1,.36,1)">
            <line x1="110" y1="110" x2="110" y2="32" stroke="var(--fg)" stroke-width="2.5" stroke-linecap="round"/>
            <circle cx="110" cy="110" r="5" fill="var(--fg)"/><circle cx="110" cy="110" r="2.3" fill="var(--card)"/>
          </g>
        </svg>
      </div>
      <div class="center">
        <div id="ocBig" class="big">--</div>
        <div id="ocCap" class="cap">restante</div>
      </div>
      <div class="rows">
        <div class="k">Ativos</div><div id="ocActive" class="v">--</div>
        <div class="k">Input/Out/Reason</div><div id="ocIOR" class="v">--</div>
        <div class="k">Cache read</div><div id="ocCache" class="v">--</div>
        <div class="k">Cost / steps</div><div id="ocCost" class="v">--</div>
      </div>
      <div id="ocRenew" class="foot"></div>
    </div>
  </div>

  <div class="card" style="margin-top:12px;">
    <h2>Combinado</h2>
    <div class="bar" aria-label="offload">
      <div id="barAgy" class="agy" style="width:100%"></div>
      <div id="barOc" class="oc" style="width:0%"></div>
    </div>
    <div class="legend">
      <span><span class="dot" style="background:#10b981"></span>Antigravity <b id="agyShare" class="mono">--%</b></span>
      <span><span class="dot" style="background:#14b8a6"></span>OpenCode <b id="ocShare" class="mono">--%</b></span>
      <span>Autonomia <b id="autoMul" class="mono">--x</b></span>
      <span>Perfil <b id="profile" class="mono">--</b></span>
      <span>OC <b id="ocEnabled" class="mono">--</b></span>
    </div>
    <div id="models" class="foot"></div>
  </div>

  <div class="actions">
    <button id="refreshBtn" class="primary">Atualizar</button>
    <button id="menuBtn">Menu / Configurar</button>
  </div>
  <div id="err" class="err"></div>
  <div class="foot">Uso real local (transcripts AGY + opencode stats --json) vs. limites configurados. Atualiza a cada poll.</div>

<script nonce="${n}">
  const vscode = acquireVsCodeApi();
  const $ = (id) => document.getElementById(id);
  function fmtTokens(n) {
    if (n == null || !isFinite(n)) return '--';
    const a = Math.abs(n);
    if (a >= 1000000) return (n/1000000).toFixed(1) + 'M';
    if (a >= 10000) return (n/1000).toFixed(1) + 'k';
    if (a >= 1000) return (n/1000).toFixed(2) + 'k';
    return String(Math.round(n));
  }
  function fmtPct(n, d=1) {
    if (n == null || !isFinite(n)) return '--%';
    return (Math.round(n * Math.pow(10,d)) / Math.pow(10,d)).toFixed(d) + '%';
  }
  function clamp(n,min,max){ return Math.max(min, Math.min(max, n)); }
  function zoneColor(z){ if(z==='amber') return '#f59e0b'; if(z==='red') return '#ef4444'; if(z==='free') return '#14b8a6'; return '#10b981'; }
  function setArc(id, pct, color) {
    const el = $(id);
    const len = Math.PI * 90;
    const fill = (clamp(pct,0,100)/100) * len;
    el.setAttribute('stroke-dasharray', fill.toFixed(2) + ' ' + (len-fill).toFixed(2));
    el.setAttribute('stroke', color);
  }
  function setNeedle(id, pct) {
    const angle = -90 + (clamp(pct,0,100)/100) * 180;
    $(id).style.transform = 'rotate(' + angle + 'deg)';
  }
  function render(s, err) {
    $('err').textContent = err || '';
    if (!s) { $('subtitle').textContent = err ? 'Erro ao carregar gauge.' : 'Aguardando dados...'; return; }
    const oc = s.opencode_stats || {};
    $('zonePill').textContent = 'AGY ' + (s.zone || '--') + ' / OC ' + (s.opencode_zone || '--');
    $('subtitle').textContent = 'Atualizado via ecollm gauge --json · ' + new Date().toLocaleTimeString();

    const agyColor = zoneColor(s.zone);
    setArc('agyArc', s.used_percent || 0, agyColor);
    setNeedle('agyNeedle', s.used_percent || 0);
    $('agyBig').textContent = fmtPct(s.remaining_percent, 1);
    $('agyBig').style.color = agyColor;
    $('agyUsed').textContent = fmtTokens(s.today_antigravity_used_tokens);
    $('agyQuota').textContent = fmtTokens(s.daily_quota_tokens);
    $('agySaved').textContent = fmtTokens(s.today_saved_tokens);
    $('agyWithout').textContent = fmtTokens(s.today_without_ecollm_tokens);
    $('agyRenew').textContent = s.agy_resets_in
      ? ('Renova em ' + s.agy_resets_in + ' (janela ' + (s.agy_window_hours ?? 5) + 'h)')
      : '';

    const ocFree = !s.opencode_daily_quota_tokens || s.opencode_daily_quota_tokens <= 0;
    const ocColor = ocFree ? '#14b8a6' : zoneColor(s.opencode_zone);
    if (ocFree) {
      setArc('ocArc', 100, '#14b8a6');
      $('ocNeedle').style.display = 'none';
      $('ocBig').textContent = 'FREE';
      $('ocCap').textContent = 'sem teto';
    } else {
      $('ocNeedle').style.display = '';
      setArc('ocArc', s.opencode_used_percent || 0, ocColor);
      setNeedle('ocNeedle', s.opencode_used_percent || 0);
      $('ocBig').textContent = fmtPct(s.opencode_remaining_percent, 1);
      $('ocCap').textContent = 'restante de ' + fmtTokens(s.opencode_daily_quota_tokens);
    }
    $('ocBig').style.color = ocColor;
    $('ocActive').textContent = fmtTokens(oc.total_active_tokens || 0);
    $('ocIOR').textContent = fmtTokens(oc.input_tokens||0) + ' / ' + fmtTokens(oc.output_tokens||0) + ' / ' + fmtTokens(oc.reasoning_tokens||0);
    $('ocCache').textContent = fmtTokens(oc.cache_read_tokens||0);
    $('ocCost').textContent = '$' + Number(oc.cost||0).toFixed(4) + ' / ' + (oc.steps||0);
    $('ocRenew').textContent = s.oc_resets_in
      ? ('Renova em ' + s.oc_resets_in + ' (janela ' + (s.oc_window_hours ?? 5) + 'h)')
      : '';

    const ocShare = clamp(s.opencode_offload_percent || 0, 0, 100);
    $('barAgy').style.width = (100 - ocShare) + '%';
    $('barOc').style.width = ocShare + '%';
    $('agyShare').textContent = fmtPct(100 - ocShare, 1);
    $('ocShare').textContent = fmtPct(ocShare, 1);
    $('autoMul').textContent = Number(s.autonomy_multiplier || 1).toFixed(2) + 'x';
    $('profile').textContent = s.profile || '--';
    $('ocEnabled').textContent = s.opencode_enabled ? 'ON' : 'OFF';

    const models = (oc.models || []).slice().sort((a,b)=>((b.input_tokens+b.output_tokens+b.reasoning_tokens)-(a.input_tokens+a.output_tokens+a.reasoning_tokens))).slice(0,3);
    $('models').textContent = models.length ? ('Top modelos: ' + models.map(m => ((m.provider_id?m.provider_id+'/':'') + (m.id||'modelo')) + ' (' + fmtTokens((m.input_tokens||0)+(m.output_tokens||0)+(m.reasoning_tokens||0)) + ')').join(', ')) : 'Top modelos: --';
  }
  window.addEventListener('message', (e) => {
    const msg = e.data;
    if (msg && msg.type === 'snapshot') render(msg.snapshot, msg.error);
  });
  $('refreshBtn').addEventListener('click', () => vscode.postMessage({type:'refresh'}));
  $('menuBtn').addEventListener('click', () => vscode.postMessage({type:'menu'}));
</script>
</body>
</html>`;
}
