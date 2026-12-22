import { runTests } from "@vscode/test-electron";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import { resolveEcollmBinary } from "./helpers/fixtures";

async function main(): Promise<void> {
  // When invoked from inside VS Code / Antigravity IDE, strip inherited host
  // Electron/VS Code env vars (especially ELECTRON_RUN_AS_NODE=1) so Code.exe
  // launches as an isolated Extension Host instead of plain Node.js.
  delete process.env.ELECTRON_RUN_AS_NODE;
  for (const key of Object.keys(process.env)) {
    if (key.startsWith("VSCODE_") || key === "ANTIGRAVITY_VSCODE_HOST") {
      delete process.env[key];
    }
  }

  const extensionDevelopmentPath = path.resolve(__dirname, "../..");
  const extensionTestsPath = path.resolve(__dirname, "./suite/index");
  const ecollmBin = resolveEcollmBinary();

  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "ecollm-vscode-e2e-"));
  const userDataDir = path.join(tempRoot, "user-data");
  const extensionsDir = path.join(tempRoot, "extensions");
  const workspaceDir = path.join(tempRoot, "workspace");
  const dataDir = path.join(tempRoot, "data");
  const brainDir = path.join(tempRoot, "brain");

  fs.mkdirSync(userDataDir, { recursive: true });
  fs.mkdirSync(extensionsDir, { recursive: true });
  fs.mkdirSync(workspaceDir, { recursive: true });
  fs.mkdirSync(dataDir, { recursive: true });
  fs.mkdirSync(brainDir, { recursive: true });

  try {
    await runTests({
      extensionDevelopmentPath,
      extensionTestsPath,
      launchArgs: [
        "--disable-extensions",
        `--user-data-dir=${userDataDir}`,
        `--extensions-dir=${extensionsDir}`,
        workspaceDir,
      ],
      extensionTestsEnv: {
        ECOLLM_DATA_DIR: dataDir,
        ECOLLM_AGY_BRAIN_DIR: brainDir,
        ECOLLM_OPENCODE_BIN: "missing",
        ECOLLM_TEST_BIN: ecollmBin,
      },
    });
  } finally {
    fs.rmSync(tempRoot, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error("Failed to run EcoLLM VS Code E2E tests:", err);
  process.exit(1);
});
