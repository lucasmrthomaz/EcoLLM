export type OpenCodeModelUsage = {
  id: string;
  provider_id: string;
  steps: number;
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  cost: number;
};

export type OpenCodeTodayStats = {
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

export type AgyModelUsage = {
  id: string;
  steps: number;
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
};

export type WindowMetrics = {
  agy_window_hours: number;
  oc_window_hours: number;
  agy_window_start: string | null;
  oc_window_start: string | null;
  agy_window_tokens: number;
  agy_window_input_tokens: number;
  agy_window_output_tokens: number;
  agy_window_cache_read_tokens: number;
  agy_window_steps: number;
  agy_window_conversations: number;
  agy_exact_telemetry: boolean;
  agy_models: AgyModelUsage[];
  oc_window_tokens: number;
  agy_skipped_corrupted_lines?: number;
};

export type BurnRateMetrics = {
  elapsed_minutes: number;
  agy_tokens_per_hour: number;
  oc_tokens_per_hour: number;
  agy_eta_minutes: number | null;
  oc_eta_minutes: number | null;
  agy_eta_label: string | null;
  oc_eta_label: string | null;
};

export type SparklineBucket = {
  label: string;
  start_iso: string;
  agy_tokens: number;
  saved_tokens: number;
};

export type FilterEffectiveness = {
  category: string;
  commands: number;
  raw_tokens: number;
  compressed_tokens: number;
  saved_tokens: number;
  saved_percent: number;
};

export type RecentCommandMetric = {
  timestamp: string;
  category: string;
  command_preview: string;
  raw_tokens: number;
  compressed_tokens: number;
  saved_tokens: number;
  saved_percent: number;
  cache_id: string | null;
};

export type OpenCodeHealthSnapshot = {
  status: "healthy" | "cooldown" | "disabled" | "unavailable" | string;
  in_cooldown: boolean;
  cooldown_remaining_secs: number | null;
  cooldown_remaining_label: string | null;
  cooldown_reason: string | null;
  cooldown_model: string | null;
  cooldown_until: string | null;
};

export type GaugeSnapshot = {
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
  zone: "green" | "amber" | "red" | string;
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
  sparkline?: SparklineBucket[];
  filter_effectiveness?: FilterEffectiveness[];
  recent_commands?: RecentCommandMetric[];
  opencode_health?: OpenCodeHealthSnapshot;
};

export type CockpitPatch = {
  set_profile?: string;
  set_opencode_enabled?: boolean;
  set_daily_quota_tokens?: number;
  set_opencode_daily_quota_tokens?: number;
  set_agy_preset?: "tokens" | "free" | "pro" | "ultra";
  calibrate_agy_remaining_pct?: number;
  calibrate_agy_resets_in?: string;
  set_direct_edit_max_lines?: number;
  reset_cooldown?: boolean;
  reset_windows?: boolean;
};

export type CockpitTransport = {
  mode: "mcp-chip" | "panel";
  onRefresh: () => Promise<GaugeSnapshot | void>;
  onApply: (patch: CockpitPatch) => Promise<GaugeSnapshot | void>;
  onOpenMenu?: () => void;
};

export function fmtTokens(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "--";
  const abs = Math.abs(n);
  if (abs >= 1_000_000) return (n / 1_000_000).toFixed(1) + "M";
  if (abs >= 10_000) return (n / 1000).toFixed(1) + "k";
  if (abs >= 1_000) return (n / 1000).toFixed(2) + "k";
  return Math.round(n).toString();
}

export function fmtPct(n: number | null | undefined, digits = 0): string {
  if (n == null || !Number.isFinite(n)) return "--%";
  const factor = Math.pow(10, digits);
  return (Math.round(n * factor) / factor).toFixed(digits) + "%";
}

function zoneColor(zone: string): string {
  if (zone === "red") return "#ef4444";
  if (zone === "amber") return "#f59e0b";
  if (zone === "free" || zone === "tokens") return "#14b8a6";
  return "#10b981";
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function setArc(el: SVGPathElement, pct: number, radius: number, color: string): void {
  const clamped = Math.max(0, Math.min(100, pct));
  const halfCirc = Math.PI * radius;
  const filled = (clamped / 100) * halfCirc;
  el.setAttribute("stroke", color);
  el.setAttribute("stroke-dasharray", `${filled.toFixed(1)} ${(halfCirc + 4).toFixed(1)}`);
}

function setNeedle(el: SVGGElement, pct: number): void {
  const clamped = Math.max(0, Math.min(100, pct));
  const deg = -90 + (clamped / 100) * 180;
  el.style.transform = `rotate(${deg.toFixed(1)}deg)`;
}

function setGhostDot(el: SVGCircleElement, pct: number): void {
  const clamped = Math.max(0, Math.min(100, pct));
  const rad = Math.PI - (clamped / 100) * Math.PI;
  const cx = 110 + 90 * Math.cos(rad);
  const cy = 110 - 90 * Math.sin(rad);
  el.setAttribute("cx", cx.toFixed(1));
  el.setAttribute("cy", cy.toFixed(1));
}

export type CockpitController = {
  render: (snap: GaugeSnapshot | null, err?: string | null) => void;
  setStatus: (msg: string) => void;
};

export function mountCockpit(root: HTMLElement, transport: CockpitTransport): CockpitController {
  const isChip = transport.mode === "mcp-chip";

  const panelInner = `
    <div class="pop-head">
      <div class="pop-title">
        <span class="title-main">EcoLLM Cockpit</span>
        <span id="zonePill" class="pill">--</span>
        <span id="profilePill" class="pill subtle">perfil: --</span>
        <span id="telemetryPill" class="pill subtle">--</span>
        <span id="healthPill" class="pill subtle">OC: --</span>
      </div>
      <div class="row">
        <button id="refreshBtn" class="icon-btn" type="button" title="Atualizar">↻</button>
        ${isChip ? `<button id="closeBtn" class="icon-btn" type="button" aria-label="Fechar">×</button>` : ""}
      </div>
    </div>

    <div id="cooldownBanner" class="banner" hidden>
      <div class="banner-text">
        <strong>OpenCode em cooldown 429</strong>
        <span id="cooldownDetail">--</span>
      </div>
      <button id="bannerResetCdBtn" type="button">Limpar cooldown</button>
    </div>

    <div class="tabs" role="tablist">
      <button class="tab active" data-tab="overview" role="tab" aria-selected="true" type="button">Overview</button>
      <button class="tab" data-tab="effectiveness" role="tab" aria-selected="false" type="button">Efetividade</button>
      <button class="tab" data-tab="controls" role="tab" aria-selected="false" type="button">Controles</button>
    </div>

    <div id="tab-overview" class="tab-pane">
      <div class="gauges">
        <section class="gauge-card">
          <div class="gauge-head">
            <div>
              <div class="gauge-title">Antigravity</div>
              <div id="agySub" class="gauge-sub">janela rolling vs. quota</div>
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
            <div id="agyResetLabel" class="gauge-cap">quota restante</div>
          </div>
          <div class="mini-stats">
            <div><span class="k">Burn rate</span><span id="agyBurn" class="v mono">--</span></div>
            <div><span class="k">ETA cota</span><span id="agyEta" class="v mono">--</span></div>
            <div><span class="k">Economizado</span><span id="agySaved" class="v mono">--</span></div>
          </div>
          <div class="mini-stats">
            <div><span class="k">Janela AGY</span><span id="agyTranscript" class="v mono">--</span></div>
            <div><span class="k">Cache read</span><span id="agyCache" class="v mono">--</span></div>
            <div><span class="k">Steps / Convs</span><span id="agyConvs" class="v mono">--</span></div>
          </div>
        </section>

        <section class="gauge-card">
          <div class="gauge-head">
            <div>
              <div class="gauge-title">OpenCode</div>
              <div id="ocSub" class="gauge-sub">opencode stats --json</div>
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
            <div class="models-title">Modelos ativos</div>
            <div id="ocModels" class="models-list"><span class="muted">--</span></div>
          </div>
        </section>
      </div>

      <section class="offload">
        <div class="offload-head">
          <span>Offload &amp; Autonomia</span>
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

      <section class="spark-card">
        <div class="offload-head">
          <span>Atividade na janela (5h)</span>
          <span class="muted" style="font-size:10px">verde = uso AGY · azul = economizado</span>
        </div>
        <div id="sparkline" class="spark-bars"></div>
      </section>
    </div>

    <div id="tab-effectiveness" class="tab-pane" hidden>
      <section class="card-block">
        <div class="block-title">Efetividade por filtro (janela ativa)</div>
        <div id="filterList" class="filter-list"><span class="muted">Sem dados ainda.</span></div>
      </section>
      <section class="card-block">
        <div class="block-title">Últimos comandos rastreados</div>
        <div id="recentList" class="recent-list"><span class="muted">Sem comandos recentes.</span></div>
      </section>
    </div>

    <div id="tab-controls" class="tab-pane" hidden>
      <section class="card-block" style="margin-bottom:10px">
        <div class="block-title">Calibrar Antigravity com "View Usage" da IDE</div>
        <div class="settings" style="margin-top:6px">
          <label class="field">% restante na IDE (5h)
            <input id="calRemaining" type="number" min="0" max="100" step="1" placeholder="ex.: 82" />
          </label>
          <label class="field">Renova em (IDE)
            <input id="calResetsIn" type="text" placeholder="ex.: 4h 7m" />
          </label>
          <div class="field actions">
            <span>Sincronizar</span>
            <div class="row wrap">
              <button id="calibrateBtn" class="primary" type="button">Calibrar agora</button>
            </div>
          </div>
        </div>
        <div class="row wrap" style="margin-top:8px; gap:6px">
          <span class="muted" style="font-size:10px; align-self:center">Presets rápidos:</span>
          <button class="preset-btn" data-preset="tokens" type="button">Só tokens (0)</button>
          <button class="preset-btn" data-preset="free" type="button">Free (~1.5M)</button>
          <button class="preset-btn" data-preset="pro" type="button">AI Pro (~5.5M)</button>
          <button class="preset-btn" data-preset="ultra" type="button">AI Ultra (~20M)</button>
        </div>
      </section>

      <section class="settings">
        <label class="field">Perfil
          <select id="profileSelect">
            <option value="balanced">balanced · compressão + delega &gt;15 linhas</option>
            <option value="aggressive">aggressive · compressão máx. + delega tudo</option>
            <option value="passthrough">passthrough · sem compressão e sem bloqueio</option>
          </select>
        </label>
        <label class="field">OpenCode
          <select id="ocSelect">
            <option value="true">ON</option>
            <option value="false">OFF</option>
          </select>
        </label>
        <label class="field">Quota AGY (0 = só tokens)
          <input id="quotaAgy" type="number" min="0" step="50000" />
        </label>
        <label class="field">Quota OC (0 = Free)
          <input id="quotaOc" type="number" min="0" step="1000" />
        </label>
        <div class="field actions">
          <span>Ações</span>
          <div class="row wrap">
            <button id="applyBtn" class="primary" type="button">Aplicar</button>
            <button id="resetCdBtn" type="button">Reset Cooldown</button>
            <button id="resetWinBtn" type="button">Reset Janelas 5h</button>
          </div>
        </div>
      </section>
    </div>

    <div id="status" class="status"></div>
    <div class="footnote">EcoLLM v2 · Telemetria local real (PLANNER_RESPONSE + opencode stats --json).</div>
  `;

  root.innerHTML = isChip
    ? `<div class="ec-gauge"><div class="chip-wrap">
        <button id="chip" class="chip" type="button" aria-expanded="false" aria-controls="popover">
          <svg class="chip-icon" viewBox="0 0 24 14" aria-hidden="true">
            <path d="M 2 12 A 10 10 0 0 1 22 12" fill="none" stroke="rgba(127,127,127,.25)" stroke-width="3" stroke-linecap="round"/>
            <path id="chipArc" d="M 2 12 A 10 10 0 0 1 22 12" fill="none" stroke="#10b981" stroke-width="3" stroke-linecap="round" stroke-dasharray="0 99"/>
            <g id="chipNeedle" style="transform-origin:12px 12px; transform:rotate(-90deg); transition:transform .6s cubic-bezier(.22,1,.36,1)">
              <line x1="12" y1="12" x2="12" y2="5.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
              <circle cx="12" cy="12" r="1.6" fill="currentColor"/>
            </g>
          </svg>
          <span id="chipLabel" class="chip-label">AGY --% · OC -- · +-- salvos</span>
          <span class="chip-caret" aria-hidden="true">▾</span>
        </button>
        <div id="popover" class="popover" role="dialog" aria-label="EcoLLM Cockpit" hidden>${panelInner}</div>
      </div></div>`
    : `<div class="ec-panel">${panelInner}</div>`;

  const byId = <T extends HTMLElement = HTMLElement>(id: string) =>
    root.querySelector<T>(`#${id}`);

  const chip = byId<HTMLButtonElement>("chip");
  const chipArc = root.querySelector<SVGPathElement>("#chipArc");
  const chipNeedle = root.querySelector<SVGGElement>("#chipNeedle");
  const chipLabel = byId("chipLabel");
  const popover = byId("popover");
  const closeBtn = byId<HTMLButtonElement>("closeBtn");
  const refreshBtn = byId<HTMLButtonElement>("refreshBtn")!;
  const statusEl = byId("status")!;
  const cooldownBanner = byId("cooldownBanner")!;
  const cooldownDetail = byId("cooldownDetail")!;
  const bannerResetCdBtn = byId<HTMLButtonElement>("bannerResetCdBtn")!;

  const profileSelect = byId<HTMLSelectElement>("profileSelect")!;
  const ocSelect = byId<HTMLSelectElement>("ocSelect")!;
  const quotaAgy = byId<HTMLInputElement>("quotaAgy")!;
  const quotaOc = byId<HTMLInputElement>("quotaOc")!;
  const calRemaining = byId<HTMLInputElement>("calRemaining")!;
  const calResetsIn = byId<HTMLInputElement>("calResetsIn")!;
  const calibrateBtn = byId<HTMLButtonElement>("calibrateBtn")!;
  const presetBtns = Array.from(root.querySelectorAll<HTMLButtonElement>(".preset-btn"));
  const applyBtn = byId<HTMLButtonElement>("applyBtn")!;
  const resetCdBtn = byId<HTMLButtonElement>("resetCdBtn")!;
  const resetWinBtn = byId<HTMLButtonElement>("resetWinBtn")!;

  // Tab switching
  const tabBtns = Array.from(root.querySelectorAll<HTMLButtonElement>(".tab"));
  const panes = {
    overview: byId("tab-overview")!,
    effectiveness: byId("tab-effectiveness")!,
    controls: byId("tab-controls")!,
  };
  for (const btn of tabBtns) {
    btn.addEventListener("click", () => {
      const target = btn.dataset.tab as keyof typeof panes;
      for (const b of tabBtns) {
        const active = b === btn;
        b.classList.toggle("active", active);
        b.setAttribute("aria-selected", String(active));
      }
      (Object.keys(panes) as (keyof typeof panes)[]).forEach((k) => {
        panes[k].hidden = k !== target;
      });
    });
  }

  if (chip && popover) {
    chip.addEventListener("click", () => {
      const open = popover.hidden;
      popover.hidden = !open;
      chip.setAttribute("aria-expanded", String(open));
    });
    closeBtn?.addEventListener("click", () => {
      popover.hidden = true;
      chip.setAttribute("aria-expanded", "false");
    });
  }

  const setStatus = (msg: string) => {
    statusEl.textContent = msg;
  };

  const render = (s: GaugeSnapshot | null, err?: string | null) => {
    if (err) {
      setStatus(`Erro: ${err}`);
    }
    if (!s) return;

    const agyTokensMode =
      s.daily_quota_tokens === 0 || s.zone === "tokens" || s.agy_mode === "tokens_reais";
    const agyColor = zoneColor(agyTokensMode ? "tokens" : s.zone);
    const health = s.opencode_health;
    const oc = (s.opencode_stats ?? {}) as Partial<OpenCodeTodayStats>;
    const ocEnabled = s.opencode_enabled !== false;
    const ocInstalled = Boolean(s.opencode_installed);
    const ocInCooldown = Boolean(ocEnabled && ocInstalled && health?.in_cooldown);
    const ocAvailable = Boolean(oc.available);

    const ocColor = !ocEnabled || !ocInstalled
      ? zoneColor("tokens")
      : ocInCooldown
        ? "#ef4444"
        : zoneColor(s.opencode_zone ?? "free");

    // Chip header
    if (chip && chipArc && chipNeedle && chipLabel) {
      chip.style.setProperty("--chip-color", agyColor);
      const chipPct = agyTokensMode
        ? (s.today_antigravity_used_tokens > 0 ? 35 : 0)
        : (s.used_percent ?? 0);
      setArc(chipArc, chipPct, 10, agyColor);
      setNeedle(chipNeedle, chipPct);
      const ocTag = !ocEnabled
        ? "OC off"
        : !ocInstalled
          ? "OC n/a"
          : ocInCooldown
            ? `OC 429 (${health?.cooldown_remaining_label ?? "?"})`
            : !ocAvailable
              ? "OC --"
              : `OC ${Math.round(s.opencode_offload_percent ?? 0)}%`;
      const agyChipTxt = agyTokensMode
        ? `AGY ${fmtTokens(s.window?.agy_window_tokens ?? s.today_antigravity_used_tokens)}`
        : `AGY ${Math.round(s.remaining_percent ?? 0)}%`;
      chipLabel.textContent = `${agyChipTxt} · ${ocTag} · +${fmtTokens(s.today_saved_tokens)}`;
    }

    // Header pills
    const setText = (id: string, text: string) => {
      const el = byId(id);
      if (el) el.textContent = text;
    };
    const agyExactTokens = s.window?.agy_window_tokens ?? s.today_antigravity_used_tokens ?? 0;
    const tokTag = s.window?.agy_exact_telemetry ? "tokens: exatos" : "tokens: est.";

    setText("zonePill", agyTokensMode ? "Tokens Reais" : (s.zone ?? "--"));
    setText("profilePill", `perfil: ${s.profile ?? "balanced"}`);
    const quotaTag = agyTokensMode
      ? "modo: Tokens Reais"
      : s.agy_quota_calibrated
        ? "cota: calibrada"
        : "cota: estimada";
    setText("telemetryPill", `${tokTag} · ${quotaTag}`);

    // Strict 5-level OpenCode precedence
    let healthText: string;
    let ocZoneText: string;
    if (!ocEnabled) {
      healthText = "OC: disabled";
      ocZoneText = "off";
      cooldownBanner.hidden = true;
    } else if (!ocInstalled) {
      healthText = "OC: unavailable";
      ocZoneText = "ausente";
      cooldownBanner.hidden = true;
    } else if (ocInCooldown) {
      healthText = `OC: 429 (${health?.cooldown_remaining_label ?? "?"})`;
      ocZoneText = "429";
      cooldownBanner.hidden = false;
      cooldownDetail.textContent = ` · volta em ${health?.cooldown_remaining_label ?? "?"} (${health?.cooldown_reason ?? "limite atingido"})`;
    } else if (!ocAvailable) {
      healthText = `OC: ${health?.status && health.status !== "healthy" ? health.status : "unavailable"}`;
      ocZoneText = s.opencode_zone || "--";
      cooldownBanner.hidden = true;
    } else {
      healthText = `OC: ${health?.status || "healthy"}`;
      ocZoneText = s.opencode_zone || "free";
      cooldownBanner.hidden = true;
    }
    setText("healthPill", healthText);

    // Antigravity gauge
    setText("agyZonePill", agyTokensMode ? "Tokens Reais" : (s.zone ?? "--"));
    setText(
      "agySub",
      `janela ${s.agy_window_hours ?? 5}h · ${s.agy_resets_in ? `renova em ${s.agy_resets_in}` : "aguardando uso"}`,
    );
    const agyGaugePct = agyTokensMode
      ? s.today_antigravity_used_tokens > 0
        ? 35
        : 0
      : (s.used_percent ?? 0);
    setArc(root.querySelector<SVGPathElement>("#agyArc")!, agyGaugePct, 90, agyColor);
    setNeedle(root.querySelector<SVGGElement>("#agyNeedle")!, agyGaugePct);
    const ghostEl = root.querySelector<SVGGElement>("#agyGhost");
    if (ghostEl) ghostEl.style.display = agyTokensMode ? "none" : "";
    setGhostDot(root.querySelector<SVGCircleElement>("#agyGhostDot")!, s.without_ecollm_percent ?? 0);
    if (agyTokensMode) {
      setText("agyRemain", fmtTokens(agyExactTokens));
      setText(
        "agyResetLabel",
        s.agy_resets_in
          ? `Tokens Reais na janela (sem cota inventada) · renova ${s.agy_resets_in}`
          : "Tokens Reais na janela (sem cota inventada)",
      );
    } else {
      setText("agyRemain", fmtPct(s.remaining_percent, 0));
      if (s.agy_quota_calibrated) {
        const tokLbl = s.window?.agy_exact_telemetry === false ? "tokens est." : "tokens exatos";
        setText(
          "agyResetLabel",
          `cota calibrada · ${tokLbl}: ${fmtTokens(agyExactTokens)}${s.agy_resets_in ? ` · renova ${s.agy_resets_in}` : ""}`,
        );
      } else {
        setText(
          "agyResetLabel",
          s.agy_resets_in
            ? `restante (estimado · calibre em Controles) · renova ${s.agy_resets_in}`
            : "quota restante (estimado · calibre em Controles)",
        );
      }
    }
    setText("agyBurn", `${fmtTokens(s.burn_rate?.agy_tokens_per_hour ?? 0)}/h`);
    setText("agyEta", s.burn_rate?.agy_eta_label ?? "—");
    setText("agySaved", `+${fmtTokens(s.today_saved_tokens)}`);
    setText(
      "agyTranscript",
      fmtTokens(s.window?.agy_window_tokens ?? s.antigravity_transcript_tokens_today),
    );
    setText("agyCache", fmtTokens(s.window?.agy_window_cache_read_tokens ?? 0));
    setText(
      "agyConvs",
      `${s.window?.agy_window_steps ?? 0} / ${s.window?.agy_window_conversations ?? s.antigravity_conversations_today ?? 0}`,
    );

    // OpenCode gauge (strict 5-level precedence)
    setText("ocZonePill", ocZoneText);
    const ocTotalActive = oc.total_active_tokens ?? 0;
    let ocPct = 0;
    if (!ocEnabled) {
      setText("ocSub", "OpenCode desativado");
      setText("ocRemain", "--");
      setText("ocCap", "desativado");
    } else if (!ocInstalled) {
      setText("ocSub", "OpenCode não encontrado");
      setText("ocRemain", "--");
      setText("ocCap", "indisponível");
    } else if (ocInCooldown && !ocAvailable) {
      setText("ocSub", "stats indisponível/inválido");
      setText("ocRemain", "--");
      setText("ocCap", "cooldown 429");
    } else if (!ocAvailable) {
      setText("ocSub", "stats indisponível/inválido");
      setText("ocRemain", "--");
      setText("ocCap", "indisponível");
    } else {
      setText(
        "ocSub",
        s.oc_resets_in
          ? `janela ${s.oc_window_hours ?? 5}h · renova em ${s.oc_resets_in}`
          : "opencode stats --json",
      );
      ocPct = s.opencode_used_percent ?? (ocTotalActive > 0 ? 35 : 0);
      setText(
        "ocRemain",
        s.opencode_remaining_percent != null
          ? fmtPct(s.opencode_remaining_percent, 0)
          : fmtTokens(ocTotalActive),
      );
      setText(
        "ocCap",
        s.opencode_daily_quota_tokens > 0 ? "quota restante" : "ativos hoje (Free)",
      );
    }

    setArc(root.querySelector<SVGPathElement>("#ocArc")!, ocPct, 90, ocColor);
    setNeedle(root.querySelector<SVGGElement>("#ocNeedle")!, ocPct);
    setText("ocInput", ocAvailable ? fmtTokens(oc.input_tokens) : "--");
    setText("ocOutput", ocAvailable ? fmtTokens(oc.output_tokens) : "--");
    setText("ocReasoning", ocAvailable ? fmtTokens(oc.reasoning_tokens) : "--");
    setText("ocCache", ocAvailable ? fmtTokens(oc.cache_read_tokens) : "--");
    setText("ocSteps", ocAvailable ? String(oc.steps ?? 0) : "--");
    setText("ocCost", ocAvailable ? `$${Number(oc.cost ?? 0).toFixed(4)}` : "--");

    const modelsEl = byId("ocModels")!;
    if (ocAvailable && Array.isArray(oc.models) && oc.models.length > 0) {
      modelsEl.innerHTML = oc.models
        .slice(0, 3)
        .map((m) => {
          const name = escapeHtml([m.provider_id, m.id].filter(Boolean).join("/") || "modelo");
          const active = (m.input_tokens || 0) + (m.output_tokens || 0) + (m.reasoning_tokens || 0);
          return `<div class="model-row"><span class="model-name">${name}</span><span class="mono">${fmtTokens(active)}</span></div>`;
        })
        .join("");
    } else {
      modelsEl.innerHTML = `<span class="muted">Nenhum modelo hoje</span>`;
    }

    // Offload bar
    setText("autonomy", `${Number(s.autonomy_multiplier ?? 1).toFixed(2)}x`);
    const ocShare = Math.max(0, Math.min(100, s.opencode_offload_percent ?? 0));
    const agyShare = 100 - ocShare;
    (byId("barAgy") as HTMLElement).style.width = `${agyShare.toFixed(1)}%`;
    (byId("barOc") as HTMLElement).style.width = `${ocShare.toFixed(1)}%`;
    setText("agyShare", fmtPct(agyShare, 1));
    setText("ocShare", fmtPct(ocShare, 1));
    setText("combinedTotal", `${fmtTokens(s.combined_total_tokens)} tok`);

    // Sparkline
    const sparkEl = byId("sparkline")!;
    const buckets = s.sparkline ?? [];
    if (buckets.length > 0) {
      const maxVal = Math.max(1, ...buckets.map((b) => Math.max(b.agy_tokens, b.saved_tokens)));
      sparkEl.innerHTML = buckets
        .map((b) => {
          const hAgy = Math.max(4, Math.round((b.agy_tokens / maxVal) * 44));
          const hSav = Math.max(2, Math.round((b.saved_tokens / maxVal) * 44));
          return `<div class="spark-col" title="${escapeHtml(b.label)} · AGY ${fmtTokens(b.agy_tokens)} · Salvo ${fmtTokens(b.saved_tokens)}">
            <div class="spark-pair">
              <div class="spark-b agy" style="height:${hAgy}px"></div>
              <div class="spark-b sav" style="height:${hSav}px"></div>
            </div>
            <span class="spark-lbl">${escapeHtml(b.label)}</span>
          </div>`;
        })
        .join("");
    } else {
      sparkEl.innerHTML = `<span class="muted" style="font-size:10px">Sem eventos na janela.</span>`;
    }

    // Effectiveness tab
    const filterEl = byId("filterList")!;
    const filters = s.filter_effectiveness ?? [];
    if (filters.length > 0) {
      filterEl.innerHTML = filters
        .map((f) => {
          const pct = Math.max(0, Math.min(100, f.saved_percent));
          return `<div class="filter-row">
            <div class="filter-meta">
              <span class="mono"><b>${escapeHtml(f.category)}</b> (${f.commands}x)</span>
              <span class="mono">+${fmtTokens(f.saved_tokens)} (${fmtPct(pct, 1)})</span>
            </div>
            <div class="filter-bar"><div class="filter-fill" style="width:${pct.toFixed(1)}%"></div></div>
          </div>`;
        })
        .join("");
    } else {
      filterEl.innerHTML = `<span class="muted">Sem comandos filtrados ainda.</span>`;
    }

    const recentEl = byId("recentList")!;
    const recents = s.recent_commands ?? [];
    if (recents.length > 0) {
      recentEl.innerHTML = recents
        .map(
          (r) => `<div class="recent-row">
            <span class="pill subtle">${escapeHtml(r.category)}</span>
            <span class="recent-cmd mono">${escapeHtml(r.command_preview)}</span>
            <span class="mono" style="color:var(--green)">-${fmtPct(r.saved_percent, 0)}</span>
          </div>`,
        )
        .join("");
    } else {
      recentEl.innerHTML = `<span class="muted">Sem comandos recentes.</span>`;
    }

    // Sync controls inputs (only when not actively focused)
    if (document.activeElement !== profileSelect) profileSelect.value = s.profile ?? "balanced";
    if (document.activeElement !== ocSelect) ocSelect.value = String(Boolean(s.opencode_enabled));
    if (document.activeElement !== quotaAgy) quotaAgy.value = String(s.daily_quota_tokens ?? 0);
    if (document.activeElement !== quotaOc) quotaOc.value = String(s.opencode_daily_quota_tokens ?? 0);
  };

  const runAction = async (label: string, fn: () => Promise<GaugeSnapshot | void>) => {
    setStatus(label);
    try {
      const updated = await fn();
      if (updated) render(updated, null);
      setStatus("Atualizado.");
    } catch (e: any) {
      setStatus(`Erro: ${e?.message ?? String(e)}`);
    }
  };

  refreshBtn.addEventListener("click", () => void runAction("Atualizando...", transport.onRefresh));
  applyBtn.addEventListener("click", () => {
    const rawAgy = quotaAgy.value.trim();
    const parsedAgy = rawAgy === "" ? 0 : Math.max(0, Number(rawAgy) || 0);
    const patch: CockpitPatch = {
      set_profile: profileSelect.value,
      set_opencode_enabled: ocSelect.value === "true",
      set_daily_quota_tokens: parsedAgy,
      set_opencode_daily_quota_tokens: Math.max(0, Number(quotaOc.value) || 0),
    };
    void runAction("Salvando...", () => transport.onApply(patch));
  });
  calibrateBtn.addEventListener("click", () => {
    const remRaw = calRemaining.value.trim();
    const resetsRaw = calResetsIn.value.trim();
    const patch: CockpitPatch = {};
    if (remRaw !== "") {
      const remNum = Number(remRaw);
      if (!Number.isFinite(remNum) || remNum < 0 || remNum > 100) {
        setStatus("Erro: informe % restante entre 0 e 100.");
        return;
      }
      patch.calibrate_agy_remaining_pct = remNum;
    }
    if (resetsRaw !== "") {
      patch.calibrate_agy_resets_in = resetsRaw;
    }
    if (patch.calibrate_agy_remaining_pct == null && !patch.calibrate_agy_resets_in) {
      setStatus("Informe o % restante e/ou o tempo 'Renova em' da IDE.");
      return;
    }
    void runAction("Calibrando com View Usage...", () => transport.onApply(patch));
  });
  for (const btn of presetBtns) {
    btn.addEventListener("click", () => {
      const preset = btn.dataset.preset as CockpitPatch["set_agy_preset"];
      if (!preset) return;
      void runAction(`Aplicando preset ${preset}...`, () =>
        transport.onApply({ set_agy_preset: preset }),
      );
    });
  }
  const handleResetCd = () =>
    void runAction("Limpando cooldown...", () => transport.onApply({ reset_cooldown: true }));
  resetCdBtn.addEventListener("click", handleResetCd);
  bannerResetCdBtn.addEventListener("click", handleResetCd);
  resetWinBtn.addEventListener("click", () =>
    void runAction("Reiniciando janelas 5h...", () => transport.onApply({ reset_windows: true })),
  );

  return { render, setStatus };
}
