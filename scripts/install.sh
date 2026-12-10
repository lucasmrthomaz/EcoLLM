#!/usr/bin/env bash
set -euo pipefail

SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
  SKIP_BUILD=1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
PLUGIN_SRC="$REPO_ROOT/plugin"
TARGET_DIR="$HOME/.gemini/config/plugins/ecollm"
BIN_DIR="$TARGET_DIR/bin"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "Building EcoLLM release binary..."
  (cd "$REPO_ROOT" && cargo build --release)
fi

BIN_SRC="$REPO_ROOT/target/release/ecollm"
if [[ ! -f "$BIN_SRC" ]]; then
  echo "Compiled binary not found at $BIN_SRC" >&2
  exit 1
fi

echo "Installing EcoLLM plugin to $TARGET_DIR..."
mkdir -p "$TARGET_DIR" "$BIN_DIR"

cp "$PLUGIN_SRC/plugin.json" "$TARGET_DIR/plugin.json"
cp -R "$PLUGIN_SRC/assets" "$TARGET_DIR/"
cp -R "$PLUGIN_SRC/rules" "$TARGET_DIR/"
cp -R "$PLUGIN_SRC/skills" "$TARGET_DIR/"
cp "$BIN_SRC" "$BIN_DIR/ecollm"
chmod +x "$BIN_DIR/ecollm"

cat > "$TARGET_DIR/hooks.json" <<'EOF'
{
  "ecollm-compressor": {
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [
          {
            "type": "command",
            "command": "./bin/ecollm hook pre-tool",
            "timeout": 10
          }
        ]
      }
    ],
    "PreInvocation": [
      {
        "type": "command",
        "command": "./bin/ecollm hook pre-invocation",
        "timeout": 5
      }
    ]
  }
}
EOF

echo "Running EcoLLM doctor..."
"$BIN_DIR/ecollm" doctor
echo "EcoLLM plugin installed successfully."
