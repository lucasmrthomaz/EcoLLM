import * as assert from "assert";
import * as vscode from "vscode";
import type { EcoLlmExtensionApi } from "../../src/extension";
import {
  createScenario,
  runEcollmCalibrate,
  ScenarioPaths,
  writeCleanTranscript,
  writeCorruptedTranscript,
} from "../helpers/fixtures";

describe("EcoLLM Extension Host Real E2E Suite (Layer 1B)", function () {
  this.timeout(30000);

  let api: EcoLlmExtensionApi;
  let origConsoleError: typeof console.error;
  let capturedConsoleErrors: string[] = [];
  let initialEnv: {
    dataDir: string | undefined;
    brainDir: string | undefined;
    testBin: string | undefined;
  };
  const scenarios: ScenarioPaths[] = [];

  function applyScenarioEnv(sc: ScenarioPaths): void {
    process.env.ECOLLM_DATA_DIR = sc.dataDir;
    process.env.ECOLLM_AGY_BRAIN_DIR = sc.brainDir;
    process.env.ECOLLM_TEST_BIN = sc.ecollmBin;
  }

  function trackScenario(): ScenarioPaths {
    const sc = createScenario("ecollm-e2e-");
    scenarios.push(sc);
    return sc;
  }

  before(async () => {
    initialEnv = {
      dataDir: process.env.ECOLLM_DATA_DIR,
      brainDir: process.env.ECOLLM_AGY_BRAIN_DIR,
      testBin: process.env.ECOLLM_TEST_BIN,
    };

    origConsoleError = console.error;
    console.error = (...args: unknown[]) => {
      capturedConsoleErrors.push(args.map(String).join(" "));
      origConsoleError(...args);
    };

    const ext = vscode.extensions.getExtension<EcoLlmExtensionApi>("ecollm.ecollm-statusbar");
    assert.ok(ext, "Expected ecollm.ecollm-statusbar extension to be registered");
    api = await ext.activate();
    assert.ok(api, "Expected EcoLlmExtensionApi to be exported by activate()");
    await api.pollNow();
  });

  beforeEach(() => {
    capturedConsoleErrors = [];
  });

  afterEach(async () => {
    api.closePanel();
    if (initialEnv.dataDir !== undefined) process.env.ECOLLM_DATA_DIR = initialEnv.dataDir;
    else delete process.env.ECOLLM_DATA_DIR;
    if (initialEnv.brainDir !== undefined) process.env.ECOLLM_AGY_BRAIN_DIR = initialEnv.brainDir;
    else delete process.env.ECOLLM_AGY_BRAIN_DIR;
    if (initialEnv.testBin !== undefined) process.env.ECOLLM_TEST_BIN = initialEnv.testBin;
    else delete process.env.ECOLLM_TEST_BIN;

    while (scenarios.length > 0) {
      scenarios.pop()!.cleanup();
    }
  });

  after(() => {
    console.error = origConsoleError;
  });

  it("Scenario 1: Antigravity transcript updates status bar, tooltip, snapshot, and webview panel with 0 errors", async () => {
    const sc = trackScenario();
    writeCleanTranscript(sc.brainDir, "conv-e2e-ok", [
      { input_tokens: 40000, output_tokens: 15000, cache_read_tokens: 8000 },
    ]);
    applyScenarioEnv(sc);

    await api.pollNow();
    api.openPanel();
    const state = api.getState();

    assert.strictEqual(state.lastError, undefined);
    assert.deepStrictEqual(capturedConsoleErrors, []);
    assert.ok(state.lastSnapshot, "Expected lastSnapshot");
    assert.strictEqual(state.lastSnapshot.profile, "aggressive");
    assert.strictEqual(state.lastSnapshot.window?.agy_window_tokens, 55000);
    assert.strictEqual(state.statusTone, "normal");
    assert.strictEqual(state.hasErrorBackground, false);
    assert.ok(state.statusText.includes("AGY 55.0k"), state.statusText);
    assert.strictEqual(state.panelOpen, true);
    assert.ok(state.panelHtml?.includes("EcoLLM Cockpit"));
    assert.ok(state.panelHtml?.includes("acquireVsCodeApi"));
  });

  it("Scenario 2: AGY in Tokens Reais mode (0 / uncalibrated) shows AGY 0 with no invented percentage", async () => {
    const sc = trackScenario();
    applyScenarioEnv(sc);

    await api.pollNow();
    api.openPanel();
    const state = api.getState();

    assert.strictEqual(state.lastError, undefined);
    assert.deepStrictEqual(capturedConsoleErrors, []);
    assert.ok(state.lastSnapshot);
    assert.strictEqual(state.lastSnapshot.daily_quota_tokens, 0);
    assert.strictEqual(state.lastSnapshot.agy_quota_calibrated, false);
    assert.strictEqual(state.lastSnapshot.agy_mode, "tokens_reais");
    assert.strictEqual(state.lastSnapshot.zone, "tokens");
    assert.ok(state.statusText.includes("AGY 0"), state.statusText);
    assert.ok(!/AGY \d+%/.test(state.statusText), state.statusText);
    assert.ok(state.statusTooltip.includes("Tokens Reais"), state.statusTooltip);
    assert.strictEqual(state.panelOpen, true);
  });

  it("Scenario 3: AGY calibrated (82% / 4h 7m) shows calibrated percentage and distinguishes quota vs exact tokens in tooltip", async () => {
    const sc = trackScenario();
    writeCleanTranscript(sc.brainDir, "conv-e2e-cal", [
      { input_tokens: 120000, output_tokens: 60000, cache_read_tokens: 15000 },
    ]);
    runEcollmCalibrate(sc, 82, "4h 7m");
    applyScenarioEnv(sc);

    await api.pollNow();
    api.openPanel();
    const state = api.getState();

    assert.strictEqual(state.lastError, undefined);
    assert.deepStrictEqual(capturedConsoleErrors, []);
    assert.ok(state.lastSnapshot);
    assert.strictEqual(state.lastSnapshot.agy_quota_calibrated, true);
    assert.strictEqual(state.lastSnapshot.agy_mode, "calibrated");
    assert.match(state.statusText, /AGY 8[123]%/);
    assert.ok(state.statusTooltip.includes("cota calibrada"), state.statusTooltip);
    assert.ok(state.statusTooltip.includes("tokens exatos"), state.statusTooltip);
    assert.match(state.statusTooltip, /4h [67]m/);
    assert.strictEqual(state.panelOpen, true);
  });

  it("Scenario 4: transcript.jsonl with partial/corrupted lines and invalid UTF-8 counts exact valid tokens with 0 unhandled errors", async () => {
    const sc = trackScenario();
    writeCorruptedTranscript(sc.brainDir, "conv-e2e-corrupt", [
      { input_tokens: 10000, output_tokens: 2000, cache_read_tokens: 1000 },
      { input_tokens: 5000, output_tokens: 3000, cache_read_tokens: 500 },
    ]);
    applyScenarioEnv(sc);

    await api.pollNow();
    api.openPanel();
    const state = api.getState();

    assert.strictEqual(state.lastError, undefined);
    assert.deepStrictEqual(capturedConsoleErrors, []);
    assert.ok(state.lastSnapshot);
    assert.ok(
      (state.lastSnapshot.window?.agy_skipped_corrupted_lines ?? 0) >= 1,
      `Expected >= 1 skipped lines, got ${state.lastSnapshot.window?.agy_skipped_corrupted_lines}`,
    );
    assert.strictEqual(state.lastSnapshot.window?.agy_window_tokens, 20000);
    assert.ok(state.statusText.includes("AGY 20.0k"), state.statusText);
    assert.strictEqual(state.panelOpen, true);
  });
});
