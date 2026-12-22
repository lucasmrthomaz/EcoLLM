import * as vscode from "vscode";
import { execFile, ExecFileException } from "child_process";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import { buildCockpitWebviewHtml } from "./cockpitHtml";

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

type WindowMetrics = {
  agy_window_hours: number;
  oc_window_hours: number;
  agy_window_tokens: number;
  agy_window_cache_read_tokens: number;
  agy_window_steps: number;
  agy_window_conversations: number;
  agy_exact_telemetry: boolean;
  agy_skipped_corrupted_lines?: number;
};

type BurnRateMetrics = {
  agy_tokens_per_hour: number;
  oc_tokens_per_hour: number;
  agy_eta_label: string | null;
  oc_eta_label: string | null;
};

type OpenCodeHealthSnapshot = {
  status: string;
  in_cooldown: boolean;
  cooldown_remaining_label: string | null;
  cooldown_reason: string | null;
};

type GaugeSnapshot = {
  daily_quota_tokens: number;
  agy_quota_calibrated?: boolean;
  agy_mode?: string;
  warnings?: string[];
  errors?: string[];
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
  agy_resets_in_secs?: number | null;
  oc_resets_in_secs?: number | null;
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
  window?: WindowMetrics;
  burn_rate?: BurnRateMetrics;
  opencode_health?: OpenCodeHealthSnapshot;
};

type CockpitPatch = {
  set_profile?: string;
  set_opencode_enabled?: boolean;
  set_daily_quota_tokens?: number;
  set_opencode_daily_quota_tokens?: number;
  set_agy_preset?: string;
  calibrate_agy_remaining_pct?: number;
  calibrate_agy_resets_in?: string;
  reset_cooldown?: boolean;
  reset_windows?: boolean;
};

export type StatusTone = "normal" | "warning" | "error";

export type EcoLlmExtensionApi = {
  pollNow: () => Promise<void>;
  openPanel: () => void;
  closePanel: () => void;
  getState: () => {
    statusText: string;
    statusTooltip: string;
    statusTone: StatusTone;
    hasErrorBackground: boolean;
    hasWarningBackground: boolean;
    lastSnapshot: GaugeSnapshot | undefined;
    lastError: string | undefined;
    panelOpen: boolean;
    panelHtml: string | undefined;
  };
};

let statusItem: vscode.StatusBarItem;
let timer: NodeJS.Timeout | undefined;
let lastSnapshot: GaugeSnapshot | undefined;
let lastError: string | undefined;
let inFlightPoll: Promise<void> | undefined;
let repollRequested = false;
let panel: vscode.WebviewPanel | undefined;
let panelHtml: string | undefined;
let disposed = false;
let statusTone: StatusTone = "normal";

export function activate(context: vscode.ExtensionContext): EcoLlmExtensionApi {
  disposed = false;
  lastSnapshot = undefined;
  lastError = undefined;
  inFlightPoll = undefined;
  repollRequested = false;
  panel = undefined;
  panelHtml = undefined;
  statusTone = "normal";

  statusItem = vscode.window.createStatusBarItem("ecollm.gauge", vscode.StatusBarAlignment.Right, 1000);
  statusItem.name = "EcoLLM Cockpit";
  statusItem.command = "ecollm.gauge.menu";
  statusItem.text = "$(dashboard) EcoLLM …";
  statusItem.tooltip = "EcoLLM Cockpit: carregando...";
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

  return {
    pollNow: () => pollOnce(),
    openPanel: () => openPanel(context),
    closePanel: () => {
      panel?.dispose();
      panel = undefined;
      panelHtml = undefined;
    },
    getState: () => ({
      statusText: statusItem?.text ?? "",
      statusTooltip:
        typeof statusItem?.tooltip === "string"
          ? statusItem.tooltip
          : statusItem?.tooltip?.value ?? "",
      statusTone,
      hasErrorBackground: statusTone === "error",
      hasWarningBackground: statusTone === "warning",
      lastSnapshot,
      lastError,
      panelOpen: panel !== undefined,
      panelHtml,
    }),
  };
}

export function deactivate(): void {
  disposed = true;
  if (timer) {
    clearInterval(timer);
    timer = undefined;
  }
  panel?.dispose();
  panel = undefined;
  panelHtml = undefined;
}

function restartTimer(): void {
  if (timer) {
    clearInterval(timer);
    timer = undefined;
  }
  if (disposed) return;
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
  const testBin = (process.env.ECOLLM_TEST_BIN ?? "").trim();
  if (testBin) {
    return testBin;
  }
  const homeDir = os.homedir() || process.env.USERPROFILE || process.env.HOME || "";
  const exe = process.platform === "win32" ? "ecollm.exe" : "ecollm";
  if (homeDir) {
    const defaultPath = path.join(homeDir, ".gemini", "config", "plugins", "ecollm", "bin", exe);
    try {
      if (fs.existsSync(defaultPath)) {
        return defaultPath;
      }
    } catch {
      // fall back to PATH
    }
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

async function runSinglePoll(): Promise<void> {
  if (disposed) return;
  try {
    const bin = resolveBinary();
    const { stdout } = await execFileText(bin, ["gauge", "--json"], 20000);
    if (disposed) return;
    const parsed = JSON.parse(stdout) as GaugeSnapshot;
    if (!parsed || typeof parsed !== "object" || typeof parsed.daily_quota_tokens !== "number") {
      throw new Error("invalid gauge JSON");
    }
    lastSnapshot = parsed;
    lastError = undefined;
    renderStatus(parsed);
    postToPanel(parsed, undefined);
  } catch (err: any) {
    if (disposed) return;
    lastError = err?.message ? String(err.message) : String(err);
    renderError(lastError);
    postToPanel(lastSnapshot, lastError);
  }
}

async function pollOnce(): Promise<void> {
  if (disposed) {
    return;
  }
  if (inFlightPoll) {
    repollRequested = true;
    await inFlightPoll;
    return;
  }
  inFlightPoll = (async () => {
    do {
      repollRequested = false;
      if (disposed) break;
      await runSinglePoll();
    } while (repollRequested && !disposed);
  })().finally(() => {
    inFlightPoll = undefined;
  });
  await inFlightPoll;
}

async function applyPatch(patch: CockpitPatch): Promise<void> {
  const bin = resolveBinary();
  if (patch.set_profile) {
    await execFileText(bin, ["mode", patch.set_profile], 20000);
  }
  if (typeof patch.set_opencode_enabled === "boolean") {
    await execFileText(bin, ["opencode", patch.set_opencode_enabled ? "on" : "off"], 20000);
  }
  if (typeof patch.set_daily_quota_tokens === "number" && patch.set_daily_quota_tokens >= 0) {
    await execFileText(bin, ["gauge", "set", "--agy-quota", String(Math.round(patch.set_daily_quota_tokens))], 20000);
  }
  if (
    patch.set_agy_preset ||
    typeof patch.calibrate_agy_remaining_pct === "number" ||
    patch.calibrate_agy_resets_in
  ) {
    const calArgs = ["gauge", "calibrate"];
    if (patch.set_agy_preset) {
      calArgs.push("--preset", patch.set_agy_preset);
    }
    if (typeof patch.calibrate_agy_remaining_pct === "number") {
      calArgs.push("--remaining", String(patch.calibrate_agy_remaining_pct));
    }
    if (patch.calibrate_agy_resets_in) {
      calArgs.push("--resets-in", patch.calibrate_agy_resets_in);
    }
    await execFileText(bin, calArgs, 20000);
  }
  if (typeof patch.set_opencode_daily_quota_tokens === "number" && patch.set_opencode_daily_quota_tokens >= 0) {
    await execFileText(bin, ["gauge", "set", "--oc-quota", String(Math.round(patch.set_opencode_daily_quota_tokens))], 20000);
  }
  if (patch.reset_cooldown) {
    await execFileText(bin, ["opencode", "reset-cooldown"], 20000);
  }
  if (patch.reset_windows) {
    await execFileText(bin, ["gauge", "set", "--reset-windows"], 20000);
  }
  await pollOnce();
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
  if (zone === "free" || zone === "tokens") return "🟦";
  return "🟢";
}

function bar(pct: number, width = 10): string {
  const clamped = Math.max(0, Math.min(100, pct));
  const filled = Math.round((clamped / 100) * width);
  return "▓".repeat(filled) + "░".repeat(Math.max(0, width - filled));
}

function renderStatus(s: GaugeSnapshot): void {
  if (disposed) return;

  const tokensMode =
    s.daily_quota_tokens === 0 || s.zone === "tokens" || s.agy_mode === "tokens_reais";
  const rem = Math.round(s.remaining_percent ?? 0);
  const off = Math.round(s.opencode_offload_percent ?? 0);
  const agyTokens = s.window?.agy_window_tokens ?? s.today_antigravity_used_tokens;
  const agyPart = tokensMode ? `AGY ${fmtTokens(agyTokens)}` : `AGY ${rem}%`;

  const ocEnabled = s.opencode_enabled !== false;
  const ocInstalled = Boolean(s.opencode_installed);
  const ocInCooldown = Boolean(ocEnabled && ocInstalled && s.opencode_health?.in_cooldown);
  const ocAvailable = Boolean(s.opencode_stats?.available);

  let ocPart: string;
  if (!ocEnabled) {
    ocPart = "OC off";
  } else if (!ocInstalled) {
    ocPart = "OC n/a";
  } else if (ocInCooldown) {
    ocPart = `$(warning) OC 429 (${s.opencode_health?.cooldown_remaining_label ?? "?"})`;
  } else if (!ocAvailable) {
    ocPart = "OC --";
  } else {
    ocPart = `OC ${off}%`;
  }

  statusItem.text = `$(dashboard) ${agyPart} · ${ocPart} · +${fmtTokens(s.today_saved_tokens)}`;

  if ((!tokensMode && s.zone === "red") || ocInCooldown) {
    statusTone = "error";
    statusItem.color = undefined;
    statusItem.backgroundColor = new vscode.ThemeColor("statusBarItem.errorBackground");
  } else if (!tokensMode && s.zone === "amber") {
    statusTone = "warning";
    statusItem.color = undefined;
    statusItem.backgroundColor = new vscode.ThemeColor("statusBarItem.warningBackground");
  } else {
    statusTone = "normal";
    statusItem.color = "#10b981";
    statusItem.backgroundColor = undefined;
  }

  statusItem.tooltip = buildTooltip(s, undefined);
}

function renderError(message: string): void {
  if (disposed) return;
  statusTone = "normal";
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

  md.appendMarkdown("**EcoLLM Cockpit**\n\n");

  if (err) {
    md.appendMarkdown(`$(warning) Erro ao ler \`ecollm gauge --json\`: ${mdEscape(err)}\n\n`);
  }

  if (!s) {
    md.appendMarkdown("_Sem snapshot ainda._\n\n");
    md.appendMarkdown("[$(refresh) Atualizar](command:ecollm.gauge.refresh)");
    return md;
  }

  const ocEnabled = s.opencode_enabled !== false;
  const ocInstalled = Boolean(s.opencode_installed);
  const ocInCooldown = Boolean(ocEnabled && ocInstalled && s.opencode_health?.in_cooldown);
  const ocAvailable = Boolean(s.opencode_stats?.available);

  if (ocInCooldown) {
    md.appendMarkdown(
      `$(warning) **OpenCode em cooldown 429** (${mdEscape(s.opencode_health?.cooldown_remaining_label ?? "?")} restante) · fallback direto Antigravity ativo\n\n`,
    );
  }

  const tokensMode =
    s.daily_quota_tokens === 0 || s.zone === "tokens" || s.agy_mode === "tokens_reais";
  const agyTokens = s.window?.agy_window_tokens ?? s.today_antigravity_used_tokens;
  const telemetryTag = s.window?.agy_exact_telemetry ? "tokens exatos" : "tokens estimados";
  const quotaTag = tokensMode
    ? "Tokens Reais (sem cota inventada)"
    : s.agy_quota_calibrated
      ? `cota calibrada (${fmtPct(s.remaining_percent, 0)} restante)`
      : "cota estimada";
  const agyZoneLabel = tokensMode ? "Tokens Reais" : s.zone;
  md.appendMarkdown(
    `**Antigravity** ${zoneEmoji(s.zone)} ${mdEscape(agyZoneLabel)} · _${telemetryTag} · ${mdEscape(quotaTag)}_\n\n`,
  );
  const agyRenew = s.agy_resets_in ? ` · Renova em ${s.agy_resets_in}` : "";
  if (tokensMode) {
    md.appendMarkdown(
      `- Janela ${s.agy_window_hours ?? 5}h: **${fmtTokens(agyTokens)}** tokens reais (sem cota inventada)${agyRenew}\n`,
    );
  } else if (s.agy_quota_calibrated) {
    md.appendMarkdown(`\`${bar(s.used_percent)}\` ${fmtPct(s.used_percent, 1)} usado\n\n`);
    md.appendMarkdown(
      `- Janela ${s.agy_window_hours ?? 5}h: cota calibrada **${fmtPct(s.remaining_percent, 1)} restante** · tokens exatos **${fmtTokens(agyTokens)}** / ${fmtTokens(s.daily_quota_tokens)}${agyRenew}\n`,
    );
  } else {
    md.appendMarkdown(`\`${bar(s.used_percent)}\` ${fmtPct(s.used_percent, 1)} usado\n\n`);
    md.appendMarkdown(
      `- Janela ${s.agy_window_hours ?? 5}h: **${fmtTokens(agyTokens)}** / ${fmtTokens(s.daily_quota_tokens)} (${fmtPct(s.remaining_percent, 1)} restante)${agyRenew}\n`,
    );
  }
  if (s.burn_rate) {
    md.appendMarkdown(
      `- Burn rate: **${fmtTokens(s.burn_rate.agy_tokens_per_hour)}/h** · ETA: **${mdEscape(s.burn_rate.agy_eta_label ?? "—")}**\n`,
    );
  }
  md.appendMarkdown(
    `- Economizado: **+${fmtTokens(s.today_saved_tokens)}** (terminal ${fmtTokens(s.today_terminal_saved_tokens)} + OpenCode ${fmtTokens(s.today_opencode_saved_tokens)})\n\n`,
  );

  const oc = (s.opencode_stats ?? {}) as Partial<OpenCodeTodayStats>;
  const ocStatusLabel = !ocEnabled
    ? "disabled"
    : !ocInstalled
      ? "unavailable"
      : ocInCooldown
        ? `429 (${s.opencode_health?.cooldown_remaining_label ?? "?"})`
        : !ocAvailable
          ? "stats indisponível/inválido"
          : (s.opencode_health?.status ?? "healthy");
  md.appendMarkdown(`**OpenCode** ${zoneEmoji(s.opencode_zone)} ${mdEscape(ocStatusLabel)}\n\n`);
  if (!ocEnabled) {
    md.appendMarkdown(`- OpenCode desativado\n\n`);
  } else if (!ocInstalled) {
    md.appendMarkdown(`- OpenCode não encontrado\n\n`);
  } else if (!ocAvailable) {
    md.appendMarkdown(`- stats indisponível/inválido\n\n`);
  } else {
    md.appendMarkdown(
      `- Ativos: **${fmtTokens(oc.total_active_tokens ?? 0)}** · Input ${fmtTokens(oc.input_tokens ?? 0)} · Output ${fmtTokens(oc.output_tokens ?? 0)} · Cost $${Number(oc.cost ?? 0).toFixed(4)}\n\n`,
    );
  }

  md.appendMarkdown("---\n\n");
  md.appendMarkdown(
    "[$(refresh) Atualizar](command:ecollm.gauge.refresh) &nbsp;·&nbsp; [$(settings-gear) Menu](command:ecollm.gauge.menu) &nbsp;·&nbsp; [$(graph) Cockpit](command:ecollm.gauge.openPanel)\n",
  );
  return md;
}

async function showMenu(): Promise<void> {
  const s = lastSnapshot;
  const picks: (vscode.QuickPickItem & { action: string })[] = [
    { label: "$(graph) Open EcoLLM Cockpit", description: "Overview · Efetividade · Controles", action: "panel" },
    { label: "$(refresh) Refresh", description: "Atualizar telemetria agora", action: "refresh" },
    { label: "$(symbol-enum) Switch Profile", description: `Atual: ${s?.profile ?? "?"}`, action: "profile" },
    {
      label: "$(plug) Toggle OpenCode",
      description: s ? (s.opencode_enabled ? "ON -> OFF" : "OFF -> ON") : "Alternar ON/OFF",
      action: "toggle-oc",
    },
    {
      label: "$(debug-restart) Reset OpenCode 429 Cooldown",
      description: s?.opencode_health?.in_cooldown
        ? `Ativo (${s.opencode_health.cooldown_remaining_label ?? "?"})`
        : "Sem cooldown ativo",
      action: "reset-cooldown",
    },
    {
      label: "$(sync) Calibrar cota AGY (View Usage)",
      description: "Sincronizar % restante e timer com a IDE",
      action: "calibrate-agy",
    },
    {
      label: "$(dashboard) Set AGY daily quota",
      description: s ? (s.daily_quota_tokens === 0 ? "Só tokens (0)" : `${s.daily_quota_tokens} tokens`) : undefined,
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
  ];

  const picked = await vscode.window.showQuickPick(picks, { placeHolder: "EcoLLM Cockpit" });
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
        await applyPatch({ set_profile: p });
        return;
      }
      case "toggle-oc":
        await applyPatch({ set_opencode_enabled: !(s?.opencode_enabled ?? true) });
        return;
      case "reset-cooldown":
        await applyPatch({ reset_cooldown: true });
        return;
      case "calibrate-agy": {
        const remInput = await vscode.window.showInputBox({
          prompt: "Porcentagem restante (5h limit) exibida em View Usage da IDE (ex.: 82)",
          placeHolder: "82",
          validateInput: (v) =>
            v.trim() === "" || (/^\d+(\.\d+)?$/.test(v.trim()) && Number(v) >= 0 && Number(v) <= 100)
              ? undefined
              : "Informe um número entre 0 e 100 (ou vazio para pular)",
        });
        if (remInput === undefined) return;
        const resetsInput = await vscode.window.showInputBox({
          prompt: "Tempo 'Resets in' exibido em View Usage da IDE (ex.: 4h 7m, 45m)",
          placeHolder: "4h 7m",
        });
        if (resetsInput === undefined) return;
        const patch: CockpitPatch = {};
        if (remInput.trim() !== "") patch.calibrate_agy_remaining_pct = Number(remInput.trim());
        if (resetsInput.trim() !== "") patch.calibrate_agy_resets_in = resetsInput.trim();
        if (patch.calibrate_agy_remaining_pct == null && !patch.calibrate_agy_resets_in) return;
        await applyPatch(patch);
        return;
      }
      case "set-agy": {
        const input = await vscode.window.showInputBox({
          prompt: "Antigravity 5h quota (tokens). Use 0 for tokens-only mode.",
          value: String(s?.daily_quota_tokens ?? 5500000),
          validateInput: (v) => (/^\d+$/.test(v) ? undefined : "Enter a non-negative integer (0 = tokens-only)"),
        });
        if (!input) return;
        await applyPatch({ set_daily_quota_tokens: Number(input) });
        return;
      }
      case "set-oc": {
        const input = await vscode.window.showInputBox({
          prompt: "OpenCode daily quota (tokens). Use 0 for Free / no fixed cap.",
          value: String(s?.opencode_daily_quota_tokens ?? 0),
          validateInput: (v) => (/^\d+$/.test(v) ? undefined : "Enter a non-negative integer (0 = Free)"),
        });
        if (!input) return;
        await applyPatch({ set_opencode_daily_quota_tokens: Number(input) });
        return;
      }
      case "reset-windows":
        await applyPatch({ reset_windows: true });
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
  if (disposed) return;
  if (panel) {
    panel.reveal(vscode.ViewColumn.Beside, true);
    postToPanel(lastSnapshot, lastError);
    return;
  }
  panel = vscode.window.createWebviewPanel(
    "ecollmGaugePanel",
    "EcoLLM Cockpit",
    { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true },
    { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [] },
  );
  panelHtml = buildCockpitWebviewHtml(nonce(), panel.webview.cspSource);
  panel.webview.html = panelHtml;
  panel.onDidDispose(() => {
    panel = undefined;
    panelHtml = undefined;
  });
  panel.webview.onDidReceiveMessage(async (msg) => {
    if (disposed || !msg || typeof msg !== "object") return;
    if (msg.type === "ready") {
      postToPanel(lastSnapshot, lastError);
      return;
    }
    if (msg.type === "refresh") {
      await pollOnce();
      return;
    }
    if (msg.type === "apply" && msg.patch) {
      try {
        await applyPatch(msg.patch as CockpitPatch);
      } catch (err: any) {
        postToPanel(lastSnapshot, err?.message ? String(err.message) : String(err));
      }
    }
  });
  postToPanel(lastSnapshot, lastError);
}

function postToPanel(snapshot: GaugeSnapshot | undefined, err: string | undefined): void {
  if (disposed || !panel) return;
  try {
    void panel.webview.postMessage({ type: "snapshot", snapshot: snapshot ?? null, error: err ?? null });
  } catch {
    // Ignore postMessage errors during panel disposal
  }
}

function nonce(): string {
  const chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
  let out = "";
  for (let i = 0; i < 32; i++) out += chars.charAt(Math.floor(Math.random() * chars.length));
  return out;
}
