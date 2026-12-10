import { App, applyDocumentTheme, applyHostStyleVariables } from "@modelcontextprotocol/ext-apps";

type GaugeSnapshot = {
  daily_quota_tokens: number;
  today_antigravity_used_tokens: number;
  today_without_ecollm_tokens: number;
  today_saved_tokens: number;
  today_terminal_saved_tokens: number;
  today_opencode_saved_tokens: number;
  today_opencode_runs: number;
  all_time_saved_tokens: number;
  all_time_raw_tokens: number;
  all_time_saved_percent: number;
  used_percent: number;
  without_ecollm_percent: number;
  remaining_percent: number;
  zone: "green" | "amber" | "red" | string;
  autonomy_multiplier: number;
  profile: string;
  opencode_enabled: boolean;
  opencode_installed: boolean;
  opencode_version: string | null;
};

const app = new App({ name: "EcoLLM Quota Gauge", version: "0.1.0" });

const els = {
  arcFill: document.getElementById("arcFill") as SVGPathElement,
  ghostDot: document.getElementById("ghostDot") as SVGCircleElement,
  needle: document.getElementById("needle") as SVGGElement,
  remainingValue: document.getElementById("remainingValue")!,
  zoneLabel: document.getElementById("zoneLabel")!,
  usedPctLabel: document.getElementById("usedPctLabel")!,
  withoutPctLabel: document.getElementById("withoutPctLabel")!,
  quotaLabel: document.getElementById("quotaLabel")!,
  ocStatus: document.getElementById("ocStatus")!,
  updatedAt: document.getElementById("updatedAt")!,
  profileBadge: document.getElementById("profileBadge")!,
  kpiRemaining: document.getElementById("kpiRemaining")!,
  kpiRemainingSub: document.getElementById("kpiRemainingSub")!,
  kpiSavedToday: document.getElementById("kpiSavedToday")!,
  kpiSavedSplit: document.getElementById("kpiSavedSplit")!,
  kpiAuto: document.getElementById("kpiAuto")!,
  kpiAllTime: document.getElementById("kpiAllTime")!,
  kpiAllTimeSub: document.getElementById("kpiAllTimeSub")!,
  profileSelect: document.getElementById("profileSelect") as HTMLSelectElement,
  ocSelect: document.getElementById("ocSelect") as HTMLSelectElement,
  quotaInput: document.getElementById("quotaInput") as HTMLInputElement,
  applyQuotaBtn: document.getElementById("applyQuotaBtn") as HTMLButtonElement,
  refreshBtn: document.getElementById("refreshBtn") as HTMLButtonElement,
  status: document.getElementById("status")!,
  runInfo: document.getElementById("runInfo")!,
  dotUsed: document.getElementById("dotUsed") as HTMLElement,
};

let lastSnapshot: GaugeSnapshot | null = null;
let busy = false;

function zoneColor(zone: string): string {
  if (zone === "amber") return "#f59e0b";
  if (zone === "red") return "#ef4444";
  return "#10b981";
}
function zoneLabel(zone: string): string {
  if (zone === "amber") return "atenção (zona âmbar)";
  if (zone === "red") return "crítico (zona vermelha)";
  return "saudável (zona verde)";
}
function fmtTokens(n: number): string {
  if (!Number.isFinite(n)) return "--";
  const abs = Math.abs(n);
  if (abs >= 1_000_000) return (n / 1_000_000).toFixed(2) + "M";
  if (abs >= 10_000) return (n / 1000).toFixed(1) + "k";
  if (abs >= 1_000) return (n / 1000).toFixed(2) + "k";
  return Math.round(n).toString();
}
function fmtPct(n: number): string {
  if (!Number.isFinite(n)) return "--%";
  return (Math.round(n * 10) / 10).toFixed(1).replace(/\.0$/, "") + "%";
}
function clamp(n: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, n));
}
function polarForPercent(pct: number): { x: number; y: number } {
  // Semi-circle from left (180deg) to right (0deg), center (110,110), radius 90
  const p = clamp(pct, 0, 100) / 100;
  const angle = Math.PI - p * Math.PI; // 180deg -> 0deg
  return { x: 110 + 90 * Math.cos(angle), y: 110 - 90 * Math.sin(angle) };
}

function renderGauge(usedPct: number, withoutPct: number, zone: string) {
  const arcLen = Math.PI * 90; // semicircle length
  const used = clamp(usedPct, 0, 100);
  const fill = (used / 100) * arcLen;
  const color = zoneColor(zone);
  els.arcFill.setAttribute("stroke-dasharray", `${fill.toFixed(2)} ${(arcLen - fill).toFixed(2)}`);
  els.arcFill.setAttribute("stroke", color);
  els.dotUsed.style.background = color;

  // needle rotation: -90deg (0%) to +90deg (100%)
  const angle = -90 + (used / 100) * 180;
  els.needle.style.transform = `rotate(${angle}deg)`;

  // ghost marker shows without-ecollm usage on same arc
  const ghostPct = clamp(withoutPct, 0, 100);
  const pt = polarForPercent(ghostPct);
  els.ghostDot.setAttribute("cx", pt.x.toFixed(2));
  els.ghostDot.setAttribute("cy", pt.y.toFixed(2));
  // if ghost exceeds 100%, tint it red to signal overflow
  els.ghostDot.setAttribute("stroke", withoutPct > 100 ? "#ef4444" : "var(--muted)");
}

function render(s: GaugeSnapshot) {
  lastSnapshot = s;
  const color = zoneColor(s.zone);
  renderGauge(s.used_percent, s.without_ecollm_percent, s.zone);

  els.remainingValue.textContent = fmtPct(s.remaining_percent);
  els.remainingValue.style.color = color;
  els.zoneLabel.textContent = zoneLabel(s.zone);
  els.zoneLabel.style.color = color;

  els.usedPctLabel.textContent = fmtPct(s.used_percent);
  els.withoutPctLabel.textContent = fmtPct(s.without_ecollm_percent) + (s.without_ecollm_percent > 100 ? " (estouraria)" : "");
  els.quotaLabel.textContent = fmtTokens(s.daily_quota_tokens);

  const oc = s.opencode_installed
    ? `OpenCode: instalado${s.opencode_version ? " v" + s.opencode_version : ""} · overlay ${s.opencode_enabled ? "ligado" : "desligado"}`
    : `OpenCode: não detectado · overlay ${s.opencode_enabled ? "ligado" : "desligado"}`;
  els.ocStatus.textContent = oc;

  els.profileBadge.textContent = `perfil: ${s.profile}`;
  els.kpiRemaining.textContent = fmtPct(s.remaining_percent);
  els.kpiRemaining.style.color = color;
  els.kpiRemainingSub.textContent = `${fmtTokens(s.today_antigravity_used_tokens)} / ${fmtTokens(s.daily_quota_tokens)} usados`;

  els.kpiSavedToday.textContent = fmtTokens(s.today_saved_tokens);
  els.kpiSavedSplit.textContent = `terminal ${fmtTokens(s.today_terminal_saved_tokens)} + OpenCode ${fmtTokens(s.today_opencode_saved_tokens)}`;

  const mult = s.autonomy_multiplier;
  els.kpiAuto.textContent = (mult >= 10 ? mult.toFixed(1) : mult.toFixed(2)) + "x";
  els.kpiAuto.style.color = mult > 1.05 ? "var(--green)" : "var(--muted)";

  els.kpiAllTime.textContent = fmtTokens(s.all_time_saved_tokens);
  els.kpiAllTimeSub.textContent = `${fmtPct(s.all_time_saved_percent)} de ${fmtTokens(s.all_time_raw_tokens)} brutos`;

  els.runInfo.textContent = `runs OpenCode hoje: ${s.today_opencode_runs}`;

  // sync controls without fighting the user mid-edit
  if (document.activeElement !== els.profileSelect) els.profileSelect.value = s.profile || "balanced";
  if (document.activeElement !== els.ocSelect) els.ocSelect.value = String(!!s.opencode_enabled);
  if (document.activeElement !== els.quotaInput) els.quotaInput.value = String(s.daily_quota_tokens);

  els.updatedAt.textContent = "Atualizado: " + new Date().toLocaleTimeString();
}

function setStatus(msg: string, isError = false) {
  els.status.textContent = msg;
  (els.status as HTMLElement).style.color = isError ? "var(--red)" : "var(--muted)";
}

function snapshotFromToolResult(result: any): GaugeSnapshot | null {
  // Prefer structuredContent.snapshot (set by host), fallback to parsing text content
  const sc = result?.structuredContent;
  if (sc && typeof sc === "object") {
    if (sc.snapshot) return sc.snapshot as GaugeSnapshot;
    if (typeof sc.daily_quota_tokens === "number" && typeof sc.zone === "string") return sc as GaugeSnapshot;
  }
  const content = result?.content;
  if (Array.isArray(content)) {
    for (const item of content) {
      if (item && item.type === "text" && typeof item.text === "string") {
        try {
          const parsed = JSON.parse(item.text);
          if (parsed && parsed.snapshot) return parsed.snapshot as GaugeSnapshot;
          if (parsed && typeof parsed.daily_quota_tokens === "number") return parsed as GaugeSnapshot;
        } catch { /* ignore */ }
      }
    }
  }
  return null;
}

async function refresh(extraArgs: Record<string, unknown> = {}) {
  if (busy) return;
  busy = true;
  try {
    const result = await app.callServerTool({ name: "ecollm_gauge_data", arguments: extraArgs });
    const snap = snapshotFromToolResult(result);
    if (snap) {
      render(snap);
      setStatus(extraArgs && Object.keys(extraArgs).length ? "Configuração aplicada." : "");
    } else {
      setStatus("Sem dados do gauge (snapshot ausente).", true);
    }
  } catch (err: any) {
    setStatus("Erro ao atualizar: " + (err?.message || String(err)), true);
  } finally {
    busy = false;
  }
}

// Host -> app handlers: register BEFORE connect()
app.ontoolresult = (result: any) => {
  const snap = snapshotFromToolResult(result);
  if (snap) {
    render(snap);
    setStatus("");
  }
};

app.ontoolinput = (_input: any) => {
  setStatus("Carregando gauge...");
};

app.onhostcontextchanged = (ctx: any) => {
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
  if (ctx?.styles?.css?.fonts) {
    // inject font css if provided
    const id = "__ecollm_host_fonts";
    let el = document.getElementById(id) as HTMLStyleElement | null;
    if (!el) { el = document.createElement("style"); el.id = id; document.head.appendChild(el); }
    el.textContent = ctx.styles.css.fonts;
  }
};

// Controls (0 model tokens: direct tool calls)
els.refreshBtn.addEventListener("click", () => { void refresh(); });
els.profileSelect.addEventListener("change", () => {
  void refresh({ set_profile: els.profileSelect.value });
});
els.ocSelect.addEventListener("change", () => {
  void refresh({ set_opencode_enabled: els.ocSelect.value === "true" });
});
els.applyQuotaBtn.addEventListener("click", () => {
  const v = parseInt(els.quotaInput.value, 10);
  if (!Number.isFinite(v) || v <= 0) { setStatus("Quota inválida.", true); return; }
  void refresh({ set_daily_quota_tokens: v });
});
els.quotaInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") els.applyQuotaBtn.click();
});

// Auto-refresh every 5s (skip when hidden)
setInterval(() => {
  if (!document.hidden) void refresh();
}, 5000);
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) void refresh();
});

async function main() {
  await app.connect();
  // Initial paint attempt (host may also push via ontoolresult)
  void refresh();
}

void main();
