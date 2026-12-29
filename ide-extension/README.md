# EcoLLM Status Bar

VS Code / Antigravity IDE status bar extension for the [EcoLLM](https://github.com/lucasmrthomaz/EcoLLM) Gauge.

## What it shows

- **Status bar chip**: `$(dashboard) AGY <remaining%|tokens> · +<saved>` (colored by Antigravity zone: green/amber/red/tokens).
- **Rich hover tooltip**: Antigravity real usage (`transcript.jsonl`) vs quota, burn rate, savings, autonomy multiplier, and quick actions.
- **Quick menu** (`EcoLLM: Gauge Menu`): refresh, switch profile (`aggressive`, `balanced`, `passthrough`), calibrate AGY quota, set AGY daily quota, open the detailed panel.
- **Gauge panel**: live Antigravity speedometer, savings/autonomy summary, sparkline, filter effectiveness, and calibration controls with `--vscode-*` theming.

## Requirements

- EcoLLM installed (`ecollm init`) and on PATH, or at the default plugin location (`~/.gemini/config/plugins/ecollm/bin/ecollm`).
- The extension polls `ecollm gauge --json` locally (no network, no model tokens).

## Settings

- `ecollm.gauge.refreshIntervalSeconds` (default `15`)
- `ecollm.gauge.binaryPath` (default `""`, auto-detect)

## Build

```bash
npm install
npm run build
npm run package
```

Produces `ecollm-statusbar.vsix`.
