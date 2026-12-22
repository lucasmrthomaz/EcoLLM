import * as assert from "assert";
import { JSDOM, VirtualConsole } from "jsdom";
import { buildCockpitWebviewHtml } from "../../src/cockpitHtml";
import {
  createScenario,
  GaugeSnapshot,
  runEcollmCalibrate,
  runEcollmGauge,
  ScenarioPaths,
  writeCleanTranscript,
  writeCooldownState,
  writeCorruptedTranscript,
  writeOpenCodeInvalidShim,
  writeOpenCodeOkShim,
} from "../helpers/fixtures";

type MountedCockpitDom = {
  dom: JSDOM;
  errors: string[];
  postedMessages: unknown[];
  deliverSnapshot: (snapshot: GaugeSnapshot, error?: string | null) => Promise<void>;
  textOf: (selector: string) => string;
  el: <T extends HTMLElement = HTMLElement>(selector: string) => T;
  close: () => void;
};

function mountRealCockpitWebview(): MountedCockpitDom {
  const html = buildCockpitWebviewHtml("test-nonce-1234", "https://vscode-webview.local");
  const errors: string[] = [];
  const postedMessages: unknown[] = [];

  const virtualConsole = new VirtualConsole();
  virtualConsole.on("jsdomError", (err: Error) => {
    errors.push(`jsdomError: ${err.message}`);
  });

  const dom = new JSDOM(html, {
    runScripts: "dangerously",
    pretendToBeVisual: true,
    url: "https://vscode-webview.local/index.html",
    virtualConsole,
    beforeParse(win) {
      (win as unknown as { acquireVsCodeApi: () => { postMessage: (m: unknown) => void } }).acquireVsCodeApi =
        () => ({
          postMessage: (msg: unknown) => {
            postedMessages.push(msg);
          },
        });
      const origError = win.console.error.bind(win.console);
      win.console.error = (...args: unknown[]) => {
        errors.push(`console.error: ${args.map(String).join(" ")}`);
        origError(...args);
      };
      win.addEventListener("error", (ev: ErrorEvent) => {
        errors.push(`window.error: ${ev.message || String(ev.error)}`);
      });
      win.addEventListener("unhandledrejection", (ev: PromiseRejectionEvent) => {
        errors.push(`unhandledrejection: ${String(ev.reason)}`);
      });
    },
  });

  const doc = dom.window.document;

  return {
    dom,
    errors,
    postedMessages,
    deliverSnapshot: async (snapshot: GaugeSnapshot, error: string | null = null) => {
      dom.window.postMessage({ type: "snapshot", snapshot, error }, "*");
      await new Promise((resolve) => setTimeout(resolve, 25));
    },
    textOf: (selector: string) => {
      const node = doc.querySelector(selector);
      assert.ok(node, `Expected element matching ${selector}`);
      return (node.textContent ?? "").trim();
    },
    el: <T extends HTMLElement = HTMLElement>(selector: string): T => {
      const node = doc.querySelector<T>(selector);
      assert.ok(node, `Expected element matching ${selector}`);
      return node;
    },
    close: () => {
      dom.window.close();
    },
  };
}

describe("Cockpit Webview Real DOM Suite (Layer 1A)", function () {
  this.timeout(20000);

  const scenarios: ScenarioPaths[] = [];
  const doms: MountedCockpitDom[] = [];

  function trackScenario(): ScenarioPaths {
    const s = createScenario("ecollm-dom-");
    scenarios.push(s);
    return s;
  }

  function trackDom(): MountedCockpitDom {
    const d = mountRealCockpitWebview();
    doms.push(d);
    return d;
  }

  afterEach(() => {
    while (doms.length > 0) {
      doms.pop()!.close();
    }
    while (scenarios.length > 0) {
      scenarios.pop()!.cleanup();
    }
  });

  it("Scenario 1: OpenCode OK renders real v2.5.1 stats, models, and healthy pill with 0 errors", async () => {
    const sc = trackScenario();
    writeOpenCodeOkShim(sc);
    writeCleanTranscript(sc.brainDir, "conv-dom-ok", [
      { input_tokens: 40000, output_tokens: 15000, cache_read_tokens: 12000 },
    ]);

    const snap = runEcollmGauge(sc);
    assert.strictEqual(snap.opencode_installed, true);
    assert.strictEqual(snap.opencode_stats.available, true);
    assert.strictEqual(snap.opencode_stats.total_active_tokens, 176501);

    const view = trackDom();
    assert.strictEqual(view.postedMessages.length, 1);
    assert.strictEqual((view.postedMessages[0] as { type?: string }).type, "ready");
    await view.deliverSnapshot(snap);

    assert.strictEqual(view.textOf("#healthPill"), "OC: healthy");
    assert.strictEqual(view.el("#cooldownBanner").hidden, true);
    const modelsHtml = view.el("#ocModels").innerHTML;
    assert.ok(modelsHtml.includes("anthropic/claude-sonnet-4"), `modelsHtml=${modelsHtml}`);
    assert.ok(modelsHtml.includes("google/gemini-2.5-pro"), `modelsHtml=${modelsHtml}`);
    assert.notStrictEqual(view.textOf("#ocRemain"), "--");
    assert.deepStrictEqual(view.errors, []);
  });

  it("Scenario 2: OpenCode in 429 cooldown prioritizes banner, OC: 429 pill, and 429 zone even when stats unavailable", async () => {
    const sc = trackScenario();
    writeOpenCodeInvalidShim(sc, "exit-1");
    writeCooldownState(sc.dataDir, {
      minutesRemaining: 22,
      reason: "Free usage limit exceeded (429)",
      statusCode: 429,
    });

    const snap = runEcollmGauge(sc);
    assert.strictEqual(snap.opencode_installed, true);
    assert.strictEqual(snap.opencode_stats.available, false);
    assert.strictEqual(snap.opencode_health?.in_cooldown, true);

    const view = trackDom();
    await view.deliverSnapshot(snap);

    assert.strictEqual(view.el("#cooldownBanner").hidden, false);
    assert.ok(view.textOf("#healthPill").includes("OC: 429"), view.textOf("#healthPill"));
    assert.strictEqual(view.textOf("#ocZonePill"), "429");
    assert.strictEqual(view.textOf("#ocSub"), "stats indisponível/inválido");
    assert.strictEqual(view.textOf("#ocRemain"), "--");
    assert.deepStrictEqual(view.errors, []);
  });

  it("Scenario 3: OpenCode missing & OpenCode invalid render honest states with 0 errors", async () => {
    // 3a: Missing OpenCode
    const scMissing = trackScenario();
    scMissing.opencodeBin = "missing";
    const snapMissing = runEcollmGauge(scMissing);
    assert.strictEqual(snapMissing.opencode_installed, false);
    assert.strictEqual(snapMissing.opencode_health?.status, "unavailable");

    const viewMissing = trackDom();
    await viewMissing.deliverSnapshot(snapMissing);

    assert.strictEqual(viewMissing.textOf("#ocZonePill"), "ausente");
    assert.strictEqual(viewMissing.textOf("#ocRemain"), "--");
    assert.strictEqual(viewMissing.textOf("#healthPill"), "OC: unavailable");
    assert.strictEqual(viewMissing.textOf("#ocSub"), "OpenCode não encontrado");
    assert.strictEqual(viewMissing.el("#cooldownBanner").hidden, true);
    assert.deepStrictEqual(viewMissing.errors, []);

    // 3b: Invalid OpenCode JSON
    const scInvalid = trackScenario();
    writeOpenCodeInvalidShim(scInvalid, "corrupt-json");
    const snapInvalid = runEcollmGauge(scInvalid);
    assert.strictEqual(snapInvalid.opencode_installed, true);
    assert.strictEqual(snapInvalid.opencode_stats.available, false);
    assert.ok((snapInvalid.warnings?.length ?? 0) > 0, "Expected warning for invalid OpenCode JSON");

    const viewInvalid = trackDom();
    await viewInvalid.deliverSnapshot(snapInvalid);

    assert.strictEqual(viewInvalid.textOf("#ocSub"), "stats indisponível/inválido");
    assert.strictEqual(viewInvalid.textOf("#ocRemain"), "--");
    assert.ok(viewInvalid.textOf("#ocModels").includes("Nenhum modelo hoje"));
    assert.deepStrictEqual(viewInvalid.errors, []);
  });

  it("Scenario 4: AGY in Tokens Reais mode (0 / uncalibrated) shows no invented percentage", async () => {
    const sc = trackScenario();
    sc.opencodeBin = "missing";
    const snap = runEcollmGauge(sc);

    assert.strictEqual(snap.daily_quota_tokens, 0);
    assert.strictEqual(snap.agy_quota_calibrated, false);
    assert.strictEqual(snap.agy_mode, "tokens_reais");
    assert.strictEqual(snap.zone, "tokens");

    const view = trackDom();
    await view.deliverSnapshot(snap);

    assert.strictEqual(view.textOf("#zonePill"), "Tokens Reais");
    assert.strictEqual(view.textOf("#agyZonePill"), "Tokens Reais");
    assert.ok(view.textOf("#telemetryPill").includes("Tokens Reais"), view.textOf("#telemetryPill"));
    assert.strictEqual(view.textOf("#agyRemain"), "0");
    assert.ok(!view.textOf("#agyRemain").includes("%"));
    assert.ok(view.textOf("#agyResetLabel").includes("Tokens Reais"), view.textOf("#agyResetLabel"));
    assert.strictEqual(view.el("#agyGhost").style.display, "none");
    assert.deepStrictEqual(view.errors, []);
  });

  it("Scenario 5: AGY calibrated (82% / 4h 7m) distinguishes calibrated quota vs exact tokens", async () => {
    const sc = trackScenario();
    writeOpenCodeOkShim(sc);
    writeCleanTranscript(sc.brainDir, "conv-dom-cal", [
      { input_tokens: 120000, output_tokens: 60000, cache_read_tokens: 15000 },
    ]);

    runEcollmCalibrate(sc, 82, "4h 7m");
    const snap = runEcollmGauge(sc);

    assert.strictEqual(snap.agy_quota_calibrated, true);
    assert.strictEqual(snap.agy_mode, "calibrated");
    assert.ok(
      snap.remaining_percent >= 81 && snap.remaining_percent <= 83,
      `remaining_percent=${snap.remaining_percent}`,
    );
    assert.match(snap.agy_resets_in ?? "", /^4h [67]m$/);

    const view = trackDom();
    await view.deliverSnapshot(snap);

    const telemetry = view.textOf("#telemetryPill");
    assert.ok(telemetry.includes("tokens: exatos"), telemetry);
    assert.ok(telemetry.includes("cota: calibrada"), telemetry);
    assert.match(view.textOf("#agyRemain"), /^8[123]%$/);

    const resetLabel = view.textOf("#agyResetLabel");
    assert.ok(resetLabel.includes("cota calibrada"), resetLabel);
    assert.ok(resetLabel.includes("tokens exatos:"), resetLabel);
    assert.match(resetLabel, /4h [67]m/);
    assert.deepStrictEqual(view.errors, []);
  });

  it("Scenario 6: transcript.jsonl with corrupted JSON, invalid UTF-8, and trailing partial line renders exact tokens with 0 errors", async () => {
    const sc = trackScenario();
    sc.opencodeBin = "missing";
    writeCorruptedTranscript(sc.brainDir, "conv-dom-corrupt", [
      { input_tokens: 10000, output_tokens: 2000, cache_read_tokens: 1000 },
      { input_tokens: 5000, output_tokens: 3000, cache_read_tokens: 500 },
    ]);

    const snap = runEcollmGauge(sc);
    assert.ok(
      (snap.window?.agy_skipped_corrupted_lines ?? 0) >= 1,
      `Expected >= 1 skipped corrupted lines, got ${snap.window?.agy_skipped_corrupted_lines}`,
    );
    assert.strictEqual(snap.window?.agy_window_tokens, 20000);
    assert.strictEqual(snap.window?.agy_exact_telemetry, true);

    const view = trackDom();
    await view.deliverSnapshot(snap);

    assert.strictEqual(view.textOf("#agyTranscript"), "20.0k");
    assert.strictEqual(view.textOf("#agyRemain"), "20.0k");
    assert.deepStrictEqual(view.errors, []);
  });
});
