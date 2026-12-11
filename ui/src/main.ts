import { App, applyDocumentTheme, applyHostStyleVariables } from "@modelcontextprotocol/ext-apps";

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
  zone: "green" | "amber" | "red" | string;
  opencode_daily_quota_tokens: number;
  opencode_stats: OpenCodeTodayStats;
  opencode_used_percent: number | null;
  opencode_remaining_percent: number | null;
  opencode_zone: string;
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

const app = new App({ name: "EcoLLM Quota Gauge", version: "0.2.0" });

const root = document.getElementById("root")!;

root.innerHTML = `
<div class="ec-gauge">
  <div class="chip-wrap">
    <button id="chip" class="chip" type="button" aria-expanded="false" aria-controls="popover">
      <svg class="chip-icon" viewBox="0 0 24 14" aria-hidden="true">
        <path d="M 2 12 A 10 10 0 0 1 22 12" fill="none" stroke="rgba(127,127,127,.25)" stroke-width="3" stroke-linecap="round"/>
        <path id="chipArc" d="M 2 12 A 10 10 0 0 1 22 12" fill="none" stroke="#10b981" stroke-width="3" stroke-linecap="round" stroke-dasharray="0 99"/>
        <g id="chipNeedle" style="transform-origin:12px 12px; transform:rotate(-90deg); transition:transform .6s cubic-bezier(.22,1,.36,1)">
          <line x1="12" y1="12" x2="12" y2="5.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
          <circle cx="12" cy="12" r="1.6" fill="currentColor"/>
        </g>
      </svg>
      <span id="chipLabel" class="chip-label">AGY --% · OC -- (--%) · +-- salvos</span>
      <span class="chip-caret" aria-hidden="true">▾</span>
    </button>

    <div id="popover" class="popover" role="dialog" aria-label="EcoLLM Gauge" hidden>
      <div class="pop-head">
        <div class="pop-title">
          <span class="title-main">EcoLLM Gauge</span>
          <span id="zonePill" class="pill">--</span>
          <span id="profilePill" class="pill subtle">perfil: --</span>
        </div>
        <button id="closeBtn" class="icon-btn" type="button" aria-label="Fechar">×</button>
      </div>

      <div class="gauges">
        <section class="gauge-card">
          <div class="gauge-head">
            <div>
              <div class="gauge-title">Antigravity</div>
              <div class="gauge-sub">transcripts + ferramentas vs. quota diária</div>
            </div>
            <span id="agyZonePill" class="pill">--</span>
          </div>
          <svg class="gauge" viewBox="0 0 220 130" aria-label="Speedometer Antigravity">
            <path d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="rgba(127,127,127,.2)" stroke-width="14" stroke-linecap="round"/>
            <path id="agyArc" d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="#10b981" stroke-width="14" stroke-linecap="round" stroke-dasharray="0 999"/>
            <g id="agyGhost"><circle id="agyGhostDot" cx="20" cy="110" r="4.5" fill="none" stroke="var(--muted)" stroke-width="2"/></g>
            <g id="agyNeedle" style="transform-origin:110px 110px; transform:rotate(-90deg); transition:transform .7s cubic-bezier(.22,1,.36,1)">
              <line x1="110" y1="110" x2="110" y2="30" stroke="var(--text)" stroke-width="2.5" stroke-linecap="round"/>
              <circle cx="110" cy="110" r="5" fill="var(--text)"/><circle cx="110" cy="110" r="2.4" fill="var(--surface)"/>
            </g>
            <g fill="var(--muted)" font-size="7" text-anchor="middle" font-family="system-ui,sans-serif">
              <text x="20" y="125">0%</text><text x="110" y="18">50%</text><text x="200" y="125">100%</text>
            </g>
          </svg>
          <div class="gauge-center">
            <div id="agyRemain" class="gauge-big">--%</div>
            <div class="gauge-cap">quota restante</div>
          </div>
          <div class="legend">
            <div class="legend-row"><span id="agyDot" class="dot" style="background:#10b981"></span><span>Com EcoLLM: <b id="agyUsedLabel" class="mono">--%</b></span></div>
            <div class="legend-row"><span class="dot ghost"></span><span>Sem EcoLLM: <b id="agyWithoutLabel" class="mono">--%</b></span></div>
            <div class="legend-row"><span class="dot muted-dot"></span><span><b id="agyQuotaLabel" class="mono">--</b> tokens de quota</span></div>
          </div>
          <div class="mini-stats">
            <div><span class="k">Transcript hoje</span><span id="agyTranscript" class="v mono">--</span></div>
            <div><span class="k">Conversas</span><span id="agyConvs" class="v mono">--</span></div>
            <div><span class="k">Economizado</span><span id="agySaved" class="v mono">--</span></div>
          </div>
        </section>

        <section class="gauge-card">
          <div class="gauge-head">
            <div>
              <div class="gauge-title">OpenCode</div>
              <div class="gauge-sub">opencode stats --json (hoje)</div>
            </div>
            <span id="ocZonePill" class="pill">--</span>
          </div>
          <svg class="gauge" viewBox="0 0 220 130" aria-label="Speedometer OpenCode">
            <path d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="rgba(127,127,127,.2)" stroke-width="14" stroke-linecap="round"/>
            <path id="ocArc" d="M 20 110 A 90 90 0 0 1 200 110" fill="none" stroke="#14b8a6" stroke-width="14" stroke-linecap="round" stroke-dasharray="0 999"/>
            <g id="ocNeedle" style="transform-origin:110px 110px; transform:rotate(-90deg); transition:transform .7s cubic-bezier(.22,1,.36,1)">
              <line x1="110" y1="110" x2="110" y2="30" stroke="var(--text)" stroke-width="2.5" stroke-linecap="round"/>
              <circle cx="110" cy="110" r="5" fill="var(--text)"/><circle cx="110" cy="110" r="2.4" fill="var(--surface)"/>
            </g>
            <g fill="var(--muted)" font-size="7" text-anchor="middle" font-family="system-ui,sans-serif">
              <text x="20" y="125">0%</text><text x="110" y="18">50%</text><text x="200" y="125">100%</text>
            </g>
          </svg>
          <div class="gauge-center">
            <div id="ocRemain" class="gauge-big">--</div>
            <div id="ocCap" class="gauge-cap">quota restante</div>
          </div>
          <div class="breakdown">
            <div><span class="k">Input</span><span id="ocInput" class="v mono">--</span></div>
            <div><span class="k">Output</span><span id="ocOutput" class="v mono">--</span></div>
            <div><span class="k">Reasoning</span><span id="ocReasoning" class="v mono">--</span></div>
            <div><span class="k">Cache read</span><span id="ocCache" class="v mono">--</span></div>
            <div><span class="k">Steps</span><span id="ocSteps" class="v mono">--</span></div>
            <div><span class="k">Cost</span><span id="ocCost" class="v mono">--</span></div>
          </div>
          <div class="models">
            <div class="models-title">Modelos ativos hoje</div>
            <div id="ocModels" class="models-list"><span class="muted">--</span></div>
          </div>
        </section>
      </div>

      <section class="offload">
        <div class="offload-head">
          <span>Offload combinado hoje</span>
          <span id="autonomy" class="mono">--x</span>
        </div>
        <div class="bar" role="img" aria-label="Distribuição de tokens">
          <div id="barAgy" class="bar-seg agy" style="width:100%"></div>
          <div id="barOc" class="bar-seg oc" style="width:0%"></div>
        </div>
        <div class="offload-legend">
          <span><span class="dot agy-dot"></span> Antigravity <b id="agyShare" class="mono">--%</b></span>
          <span><span class="dot oc-dot"></span> OpenCode <b id="ocShare" class="mono">--%</b></span>
          <span id="combinedTotal" class="muted mono">-- tok</span>
        </div>
      </section>

      <section class="settings">
        <label class="field">Perfil
          <select id="profileSelect">
            <option value="balanced">balanced</option>
            <option value="aggressive">aggressive</option>
            <option value="passthrough">passthrough</option>
          </select>
        </label>
        <label class="field">OpenCode
          <select id="ocSelect">
            <option value="true">ON</option>
            <option value="false">OFF</option>
          </select>
        </label>
        <label class="field">Quota AGY
          <input id="quotaAgy" type="number" min="1000" step="1000" />
        </label>
        <label class="field">Quota OC (0 = Free)
          <input id="quotaOc" type="number" min="0" step="1000" />
        </label>
        <div class="field actions">
          <span>&nbsp;</span>
          <div class="row">
            <button id="applyBtn" class="primary" type="button">Aplicar</button>
            <button id="refreshBtn" type="button">Refresh</button>
          </div>
        </div>
      </section>

      <div id="status" class="status"></div>
      <div class="footnote">Uso real local (transcripts AGY + opencode stats --json) vs. limites configurados.</div>
    </div>
  </div>
</div>`;

const refs = {
  chip: byId<HTMLButtonElement>("chip"),
  chipArc: byId<SVGPathElement>("chipArc"),
  chipNeedle: byId<SVGGElement>("chipNeedle"),
  chipLabel: byId("chipLabel"),
  popover: byId<HTMLElement>("popover"),
  closeBtn: byId<HTMLButtonElement>("closeBtn"),
  zonePill: byId("zonePill"),
  profilePill: byId("profilePill"),
  agyZonePill: byId("agyZonePill"),
  agyArc: byId<SVGPathElement>("agyArc"),
  agyGhostDot: byId<SVGCircleElement>("agyGhostDot"),
  agyNeedle: byId<SVGGElement>("agyNeedle"),
  agyRemain: byId("agyRemain"),
  agyUsedLabel: byId("agyUsedLabel"),
  agyWithoutLabel: byId("agyWithoutLabel"),
  agyQuotaLabel: byId("agyQuotaLabel"),
  agyDot: byId("agyDot"),
  agyTranscript: byId("agyTranscript"),
  agyConvs: byId("agyConvs"),
  agySaved: byId("agySaved"),
  ocZonePill: byId("ocZonePill"),
  ocArc: byId<SVGPathElement>("ocArc"),
  ocNeedle: byId<SVGGElement>("ocNeedle"),
  ocRemain: byId("ocRemain"),
  ocCap: byId("ocCap"),
  ocInput: byId("ocInput"),
  ocOutput: byId("ocOutput"),
  ocReasoning: byId("ocReasoning"),
  ocCache: byId("ocCache"),
  ocSteps: byId("ocSteps"),
  ocCost: byId("ocCost"),
  ocModels: byId("ocModels"),
  autonomy: byId("autonomy"),
  barAgy: byId("barAgy"),
  barOc: byId("barOc"),
  agyShare: byId("agyShare"),
  ocShare: byId("ocShare"),
  combinedTotal: byId("combinedTotal"),
  profileSelect: byId<HTMLSelectElement>("profileSelect"),
  ocSelect: byId<HTMLSelectElement>("ocSelect"),
  quotaAgy: byId<HTMLInputElement>("quotaAgy"),
  quotaOc: byId<HTMLInputElement>("quotaOc"),
  applyBtn: byId<HTMLButtonElement>("applyBtn"),
  refreshBtn: byId<HTMLButtonElement>("refreshBtn"),
  status: byId("status"),
};

let lastSnapshot: GaugeSnapshot | null = null;
let popoverOpen = false;
let busy = false;

function byId<T extends HTMLElement = HTMLElement>(id: string): T {
  return document.getElementById(id) as T;
}

function zoneColor(zone: string): string {
  if (zone === "amber") return "#f59e0b";
  if (zone === "red") return "#ef4444";
  if (zone === "free") return "#14b8a6";
  return "#10b981";
}

function zoneText(zone: string): string {
  if (zone === "amber") return "atenção";
  if (zone === "red") return "crítico";
  if (zone === "free") return "Free / Sem teto";
  return "saudável";
}

function fmtTokens(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "--";
  const abs = Math.abs(n);
  if (abs >= 1_000_000) return (n / 1_000_000).toFixed(2) + "M";
  if (abs >= 10_000) return (n / 1000).toFixed(1) + "k";
  if (abs >= 1_000) return (n / 1000).toFixed(2) + "k";
  return Math.round(n).toString();
}

function fmtPct(n: number | null | undefined, digits = 0): string {
  if (n == null || !Number.isFinite(n)) return "--%";
  return (Math.round(n * 10) / 10).toFixed(digits) + "%";
}

function fmtCost(n: number): string {
  if (!Number.isFinite(n)) return "$--";
  return n >= 1 ? "$" + n.toFixed(2) : "$" + n.toFixed(4);
}

function clamp(n: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, n));
}

function ghostPoint(pct: number): { x: number; y: number } {
  const p = clamp(pct, 0, 100) / 100;
  const angle = Math.PI - p * Math.PI;
  return { x: 110 + 90 * Math.cos(angle), y: 110 - 90 * Math.sin(angle) };
}

function setArc(path: SVGPathElement, pct: number, color: string) {
  const len = Math.PI * 90;
  const fill = (clamp(pct, 0, 100) / 100) * len;
  path.setAttribute("stroke-dasharray", `${fill.toFixed(2)} ${(len - fill).toFixed(2)}`);
  path.setAttribute("stroke", color);
}

function setNeedle(el: SVGGElement, pct: number) {
  const angle = -90 + (clamp(pct, 0, 100) / 100) * 180;
  el.style.transform = `rotate(${angle}deg)`;
}

function setStatus(msg: string, isError = false) {
  refs.status.textContent = msg;
  refs.status.style.color = isError ? "#ef4444" : "var(--muted)";
}

function setPopover(open: boolean) {
  popoverOpen = open;
  refs.popover.hidden = !open;
  refs.popover.classList.toggle("open", open);
  refs.chip.setAttribute("aria-expanded", String(open));
  if (open) {
    const rect = refs.chip.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom;
    const above = spaceBelow < 440 && rect.top > spaceBelow;
    refs.popover.classList.toggle("above", above);
  }
}

function populateModels(stats: OpenCodeTodayStats) {
  const models = (stats.models || [])
    .slice()
    .sort(
      (a, b) =>
        b.input_tokens + b.output_tokens + b.reasoning_tokens -
        (a.input_tokens + a.output_tokens + a.reasoning_tokens),
    )
    .slice(0, 4);
  if (models.length === 0) {
    refs.ocModels.innerHTML = `<span class="muted">nenhum modelo ativo hoje</span>`;
    return;
  }
  refs.ocModels.innerHTML = models
    .map((m) => {
      const active = m.input_tokens + m.output_tokens + m.reasoning_tokens;
      const label = [m.provider_id, m.id].filter(Boolean).join("/") || "modelo";
      return `<div class="model-row"><span class="model-name" title="${escapeHtml(label)}">${escapeHtml(label)}</span><span class="mono muted">${fmtTokens(active)} tok</span></div>`;
    })
    .join("");
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]!));
}

function render(s: GaugeSnapshot) {
  lastSnapshot = s;
  const agyColor = zoneColor(s.zone);
  const ocFree = !s.opencode_daily_quota_tokens || s.opencode_daily_quota_tokens <= 0;
  const ocColor = ocFree ? "#14b8a6" : zoneColor(s.opencode_zone);

  // Chip
  setArc(refs.chipArc, s.used_percent, agyColor);
  setNeedle(refs.chipNeedle, s.used_percent);
  refs.chip.style.setProperty("--chip-color", agyColor);
  refs.chipLabel.textContent = `AGY ${fmtPct(s.remaining_percent)} · OC ${fmtTokens(
    s.opencode_stats.total_active_tokens,
  )} (${fmtPct(s.opencode_offload_percent)}) · +${fmtTokens(s.today_saved_tokens)} salvos`;

  // Headers
  refs.zonePill.textContent = s.zone;
  refs.zonePill.style.color = agyColor;
  refs.zonePill.style.borderColor = agyColor + "66";
  refs.profilePill.textContent = `perfil: ${s.profile}`;
  refs.agyZonePill.textContent = zoneText(s.zone);
  refs.agyZonePill.style.color = agyColor;
  refs.agyZonePill.style.borderColor = agyColor + "66";
  refs.ocZonePill.textContent = ocFree ? "Free" : zoneText(s.opencode_zone);
  refs.ocZonePill.style.color = ocColor;
  refs.ocZonePill.style.borderColor = ocColor + "66";

  // Antigravity gauge
  setArc(refs.agyArc, s.used_percent, agyColor);
  setNeedle(refs.agyNeedle, s.used_percent);
  refs.agyDot.style.background = agyColor;
  const ghost = ghostPoint(s.without_ecollm_percent);
  refs.agyGhostDot.setAttribute("cx", ghost.x.toFixed(2));
  refs.agyGhostDot.setAttribute("cy", ghost.y.toFixed(2));
  refs.agyGhostDot.setAttribute("stroke", s.without_ecollm_percent > 100 ? "#ef4444" : "var(--muted)");
  refs.agyRemain.textContent = fmtPct(s.remaining_percent);
  refs.agyRemain.style.color = agyColor;
  refs.agyUsedLabel.textContent = fmtPct(s.used_percent);
  refs.agyWithoutLabel.textContent = fmtPct(s.without_ecollm_percent);
  refs.agyQuotaLabel.textContent = fmtTokens(s.daily_quota_tokens);
  refs.agyTranscript.textContent = fmtTokens(s.antigravity_transcript_tokens_today);
  refs.agyConvs.textContent = String(s.antigravity_conversations_today);
  refs.agySaved.textContent = fmtTokens(s.today_saved_tokens);

  // OpenCode gauge
  if (ocFree) {
    setArc(refs.ocArc, 100, "#14b8a6");
    refs.ocNeedle.style.display = "none";
    refs.ocRemain.textContent = "FREE";
    refs.ocRemain.style.color = "#14b8a6";
    refs.ocCap.textContent = "Sem teto";
  } else {
    setArc(refs.ocArc, s.opencode_used_percent ?? 0, ocColor);
    refs.ocNeedle.style.display = "";
    setNeedle(refs.ocNeedle, s.opencode_used_percent ?? 0);
    refs.ocRemain.textContent = fmtPct(s.opencode_remaining_percent);
    refs.ocRemain.style.color = ocColor;
    refs.ocCap.textContent = `de ${fmtTokens(s.opencode_daily_quota_tokens)}`;
  }

  const st = s.opencode_stats || ({} as OpenCodeTodayStats);
  refs.ocInput.textContent = fmtTokens(st.input_tokens || 0);
  refs.ocOutput.textContent = fmtTokens(st.output_tokens || 0);
  refs.ocReasoning.textContent = fmtTokens(st.reasoning_tokens || 0);
  refs.ocCache.textContent = fmtTokens(st.cache_read_tokens || 0);
  refs.ocSteps.textContent = String(st.steps || 0);
  refs.ocCost.textContent = fmtCost(st.cost || 0);
  populateModels({ ...(st as OpenCodeTodayStats) });

  // Combined offload
  const ocShare = clamp(s.opencode_offload_percent, 0, 100);
  const agyShare = clamp(100 - ocShare, 0, 100);
  refs.barAgy.style.width = `${agyShare}%`;
  refs.barOc.style.width = `${ocShare}%`;
  refs.agyShare.textContent = fmtPct(agyShare);
  refs.ocShare.textContent = fmtPct(ocShare);
  refs.combinedTotal.textContent = `${fmtTokens(s.combined_total_tokens)} tok hoje`;
  refs.autonomy.textContent =
    (s.autonomy_multiplier >= 10 ? s.autonomy_multiplier.toFixed(1) : s.autonomy_multiplier.toFixed(2)) + "x";

  // Settings sync (don't fight focused inputs)
  if (document.activeElement !== refs.profileSelect) refs.profileSelect.value = s.profile || "balanced";
  if (document.activeElement !== refs.ocSelect) refs.ocSelect.value = String(!!s.opencode_enabled);
  if (document.activeElement !== refs.quotaAgy) refs.quotaAgy.value = String(s.daily_quota_tokens);
  if (document.activeElement !== refs.quotaOc) refs.quotaOc.value = String(s.opencode_daily_quota_tokens);
}

function snapshotFromToolResult(result: any): GaugeSnapshot | null {
  const sc = result?.structuredContent;
  if (sc && typeof sc === "object") {
    if (sc.snapshot) return sc.snapshot as GaugeSnapshot;
    if (typeof sc.daily_quota_tokens === "number") return sc as GaugeSnapshot;
  }
  const content = result?.content;
  if (Array.isArray(content)) {
    for (const item of content) {
      if (item?.type === "text" && typeof item.text === "string") {
        try {
          const parsed = JSON.parse(item.text);
          if (parsed?.snapshot) return parsed.snapshot as GaugeSnapshot;
          if (typeof parsed?.daily_quota_tokens === "number") return parsed as GaugeSnapshot;
        } catch {
          /* ignore non-JSON text */
        }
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
      setStatus(Object.keys(extraArgs).length ? "Configuração aplicada." : "");
    } else {
      setStatus("Sem dados do gauge (snapshot ausente).", true);
    }
  } catch (err: any) {
    setStatus("Erro ao atualizar: " + (err?.message || String(err)), true);
  } finally {
    busy = false;
  }
}

function applySettings() {
  const args: Record<string, unknown> = {
    set_profile: refs.profileSelect.value,
    set_opencode_enabled: refs.ocSelect.value === "true",
  };
  const agy = parseInt(refs.quotaAgy.value, 10);
  if (Number.isFinite(agy) && agy > 0) args.set_daily_quota_tokens = agy;
  const oc = parseInt(refs.quotaOc.value, 10);
  if (Number.isFinite(oc) && oc >= 0) args.set_opencode_daily_quota_tokens = oc;
  void refresh(args);
}

// Host -> app handlers registered BEFORE connect()
app.ontoolresult = (result: any) => {
  const snap = snapshotFromToolResult(result);
  if (snap) {
    render(snap);
    setStatus("");
  }
};

app.ontoolinput = () => {
  setStatus("Carregando gauge...");
};

app.onhostcontextchanged = (ctx: any) => {
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
  if (ctx?.styles?.css?.fonts) {
    const id = "__ecollm_host_fonts";
    let el = document.getElementById(id) as HTMLStyleElement | null;
    if (!el) {
      el = document.createElement("style");
      el.id = id;
      document.head.appendChild(el);
    }
    el.textContent = ctx.styles.css.fonts;
  }
};

// Chip / popover interactions
refs.chip.addEventListener("click", () => setPopover(!popoverOpen));
refs.chip.addEventListener("keydown", (e) => {
  if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    setPopover(!popoverOpen);
  }
});
refs.closeBtn.addEventListener("click", () => setPopover(false));
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && popoverOpen) setPopover(false);
});
document.addEventListener("click", (e) => {
  if (!popoverOpen) return;
  const target = e.target as Node;
  if (!refs.popover.contains(target) && !refs.chip.contains(target)) setPopover(false);
});

refs.refreshBtn.addEventListener("click", () => void refresh());
refs.applyBtn.addEventListener("click", applySettings);
refs.profileSelect.addEventListener("change", () => void refresh({ set_profile: refs.profileSelect.value }));
refs.ocSelect.addEventListener("change", () =>
  void refresh({ set_opencode_enabled: refs.ocSelect.value === "true" }),
);

// Auto-refresh while visible
setInterval(() => {
  if (!document.hidden) void refresh();
}, 5000);
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) void refresh();
});

async function main() {
  await app.connect();
  void refresh();
}

void main();
