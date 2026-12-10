#!/usr/bin/env bash
set -euo pipefail

SKIP_BUILD=0
INIT_ARGS=("init")

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --profile)
      INIT_ARGS+=("--profile" "$2")
      shift 2
      ;;
    --no-path)
      INIT_ARGS+=("--no-path")
      shift
      ;;
    --uninstall)
      INIT_ARGS+=("--uninstall")
      SKIP_BUILD=1
      shift
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BIN_RELEASE="$REPO_ROOT/target/release/ecollm"
BIN_INSTALLED="$HOME/.gemini/config/plugins/ecollm/bin/ecollm"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "Building EcoLLM release binary..."
  (cd "$REPO_ROOT" && cargo build --release)
fi

if [[ -x "$BIN_RELEASE" ]]; then
  exec "$BIN_RELEASE" "${INIT_ARGS[@]}"
elif [[ -x "$BIN_INSTALLED" ]]; then
  exec "$BIN_INSTALLED" "${INIT_ARGS[@]}"
else
  echo "EcoLLM binary not found. Run without --skip-build first." >&2
  exit 1
fi
