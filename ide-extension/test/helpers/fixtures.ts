import { execFileSync } from "child_process";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";

export type WindowMetrics = {
  agy_window_hours: number;
  agy_window_tokens: number;
  agy_window_cache_read_tokens: number;
  agy_window_steps: number;
  agy_window_conversations: number;
  agy_exact_telemetry: boolean;
  agy_skipped_corrupted_lines?: number;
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
  used_percent: number;
  without_ecollm_percent: number;
  remaining_percent: number;
  zone: string;
  agy_window_hours?: number;
  agy_resets_in_secs?: number | null;
  agy_resets_in?: string | null;
  autonomy_multiplier: number;
  all_time_saved_tokens: number;
  all_time_raw_tokens: number;
  all_time_saved_percent: number;
  profile: string;
  window?: WindowMetrics;
};

export type TranscriptEntryInput = {
  created_at?: string;
  model?: string;
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens?: number;
};

export type ScenarioPaths = {
  root: string;
  dataDir: string;
  brainDir: string;
  ecollmBin: string;
  env: () => NodeJS.ProcessEnv;
  cleanup: () => void;
};

export function findRepoRoot(): string {
  let current = __dirname;
  for (let i = 0; i < 8; i++) {
    if (fs.existsSync(path.join(current, "Cargo.toml"))) {
      return current;
    }
    const parent = path.dirname(current);
    if (parent === current) break;
    current = parent;
  }
  throw new Error(`Could not locate Cargo.toml walking up from ${__dirname}`);
}

export function resolveEcollmBinary(): string {
  const override = (process.env.ECOLLM_TEST_BIN ?? "").trim();
  if (override) {
    if (!fs.existsSync(override)) {
      throw new Error(`ECOLLM_TEST_BIN points to missing binary: ${override}`);
    }
    return override;
  }

  const repoRoot = findRepoRoot();
  const exeName = process.platform === "win32" ? "ecollm.exe" : "ecollm";
  const releaseBin = path.join(repoRoot, "target", "release", exeName);
  if (fs.existsSync(releaseBin)) {
    return releaseBin;
  }
  const debugBin = path.join(repoRoot, "target", "debug", exeName);
  if (fs.existsSync(debugBin)) {
    return debugBin;
  }

  throw new Error(
    `Compiled ecollm binary not found. Checked ${releaseBin} and ${debugBin}. Run 'cargo build --release' or set ECOLLM_TEST_BIN.`,
  );
}

export function createScenario(prefix = "ecollm-test-"): ScenarioPaths {
  const ecollmBin = resolveEcollmBinary();
  const root = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  const dataDir = path.join(root, "data");
  const brainDir = path.join(root, "brain");

  fs.mkdirSync(dataDir, { recursive: true });
  fs.mkdirSync(brainDir, { recursive: true });

  const scenario: ScenarioPaths = {
    root,
    dataDir,
    brainDir,
    ecollmBin,
    env: () => ({
      ...process.env,
      ECOLLM_DATA_DIR: scenario.dataDir,
      ECOLLM_AGY_BRAIN_DIR: scenario.brainDir,
      ECOLLM_TEST_BIN: scenario.ecollmBin,
    }),
    cleanup: () => {
      fs.rmSync(root, { recursive: true, force: true });
    },
  };

  return scenario;
}

export function writeCleanTranscript(
  brainDir: string,
  convId: string,
  entries: TranscriptEntryInput[],
): string {
  const logsDir = path.join(brainDir, convId, ".system_generated", "logs");
  fs.mkdirSync(logsDir, { recursive: true });
  const filePath = path.join(logsDir, "transcript.jsonl");
  const nowMs = Date.now();
  const lines = entries.map((e, idx) =>
    JSON.stringify({
      type: "PLANNER_RESPONSE",
      created_at: e.created_at ?? new Date(nowMs - (entries.length - idx) * 60_000).toISOString(),
      model: e.model ?? "gemini-2.5-pro",
      input_tokens: e.input_tokens,
      output_tokens: e.output_tokens,
      cache_read_tokens: e.cache_read_tokens ?? 0,
    }),
  );
  fs.writeFileSync(filePath, lines.join("\n") + (lines.length > 0 ? "\n" : ""), "utf8");
  return filePath;
}

export function writeCorruptedTranscript(
  brainDir: string,
  convId: string,
  validEntries: TranscriptEntryInput[],
): string {
  const logsDir = path.join(brainDir, convId, ".system_generated", "logs");
  fs.mkdirSync(logsDir, { recursive: true });
  const filePath = path.join(logsDir, "transcript.jsonl");
  const nowMs = Date.now();

  const mkLine = (e: TranscriptEntryInput, offsetIdx: number) =>
    Buffer.from(
      JSON.stringify({
        type: "PLANNER_RESPONSE",
        created_at: e.created_at ?? new Date(nowMs - (offsetIdx + 1) * 60_000).toISOString(),
        model: e.model ?? "gemini-2.5-pro",
        input_tokens: e.input_tokens,
        output_tokens: e.output_tokens,
        cache_read_tokens: e.cache_read_tokens ?? 0,
      }) + "\n",
      "utf8",
    );

  const chunks: Buffer[] = [];
  if (validEntries.length > 0) {
    chunks.push(mkLine(validEntries[0], 0));
  }
  // Mid-file corrupted JSON line
  chunks.push(Buffer.from("{corrupt_mid_file_json_line\n", "utf8"));
  // Invalid UTF-8 bytes followed by newline
  chunks.push(Buffer.from([0xff, 0xfe, 0x7b, 0x62, 0x61, 0x64, 0x5f, 0x75, 0x74, 0x66, 0x38, 0x0a]));
  for (let i = 1; i < validEntries.length; i++) {
    chunks.push(mkLine(validEntries[i], i));
  }
  // Trailing partial line without newline (must be safely deferred without crashing)
  chunks.push(Buffer.from('{"type":"PLANNER_RESPONSE","created_at":"2026-12-22T12:00:00Z","input_tokens":', "utf8"));

  fs.writeFileSync(filePath, Buffer.concat(chunks));
  return filePath;
}

export function runEcollmGauge(scenario: ScenarioPaths): GaugeSnapshot {
  const stdout = execFileSync(scenario.ecollmBin, ["gauge", "--json"], {
    env: scenario.env(),
    encoding: "utf8",
    windowsHide: true,
    maxBuffer: 4 * 1024 * 1024,
  });
  return JSON.parse(stdout) as GaugeSnapshot;
}

export function runEcollmCalibrate(
  scenario: ScenarioPaths,
  remainingPct: number,
  resetsIn: string,
): string {
  return execFileSync(
    scenario.ecollmBin,
    ["gauge", "calibrate", "--remaining", String(remainingPct), "--resets-in", resetsIn],
    {
      env: scenario.env(),
      encoding: "utf8",
      windowsHide: true,
    },
  );
}
