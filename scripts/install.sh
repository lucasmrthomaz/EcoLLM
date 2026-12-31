#!/usr/bin/env bash
set -euo pipefail

BUILD_FROM_SOURCE=0
UNINSTALL=0
INIT_ARGS=("init")

while [[ $# -gt 0 ]]; do
  case "$1" in
    --build)
      BUILD_FROM_SOURCE=1
      shift
      ;;
    --skip-build)
      # Kept for backward compatibility; prebuilt/release binaries are used by default.
      BUILD_FROM_SOURCE=0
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
      UNINSTALL=1
      shift
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

REPO_SLUG="lucasmrthomaz/EcoLLM"
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi
REPO_ROOT=""
if [[ -n "$SCRIPT_DIR" ]]; then
  REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
fi

BIN_RELEASE="${REPO_ROOT:+$REPO_ROOT/target/release/ecollm}"
BIN_INSTALLED="$HOME/.gemini/config/plugins/ecollm/bin/ecollm"
TMP_BIN=""

cleanup() {
  if [[ -n "$TMP_BIN" && -f "$TMP_BIN" ]]; then
    rm -f "$TMP_BIN"
  fi
}
trap cleanup EXIT

detect_asset_name() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os:$arch" in
    Linux:x86_64|Linux:amd64)
      echo "ecollm-linux-x64"
      ;;
    Darwin:arm64|Darwin:aarch64)
      echo "ecollm-macos-arm64"
      ;;
    Darwin:x86_64)
      echo "ecollm-macos-x64"
      ;;
    *)
      echo ""
      ;;
  esac
}

build_from_source() {
  if [[ -z "$REPO_ROOT" || ! -f "$REPO_ROOT/Cargo.toml" ]]; then
    echo "Source repository not found. Clone the repo first or install without --build." >&2
    exit 1
  fi
  if ! command -v cargo >/dev/null 2>&1; then
    echo "Rust/Cargo is not installed. Install Rust from https://rustup.rs or run without --build." >&2
    exit 1
  fi
  echo "Building EcoLLM release binary with cargo..."
  (cd "$REPO_ROOT" && cargo build --release)
}

BIN_TO_RUN=""

if [[ "$UNINSTALL" -eq 1 ]]; then
  if [[ -x "$BIN_INSTALLED" ]]; then
    BIN_TO_RUN="$BIN_INSTALLED"
  elif [[ -n "$BIN_RELEASE" && -x "$BIN_RELEASE" ]]; then
    BIN_TO_RUN="$BIN_RELEASE"
  fi
elif [[ "$BUILD_FROM_SOURCE" -eq 1 ]]; then
  build_from_source
  if [[ -n "$BIN_RELEASE" && -x "$BIN_RELEASE" ]]; then
    BIN_TO_RUN="$BIN_RELEASE"
  fi
else
  # Smart Auto: local target/release -> GitHub Release binary -> cargo fallback
  if [[ -n "$BIN_RELEASE" && -x "$BIN_RELEASE" ]]; then
    echo "Using local release binary: $BIN_RELEASE"
    BIN_TO_RUN="$BIN_RELEASE"
  else
    ASSET_NAME="$(detect_asset_name)"
    if [[ -n "$ASSET_NAME" ]] && command -v curl >/dev/null 2>&1; then
      RELEASE_URL="https://github.com/$REPO_SLUG/releases/latest/download/$ASSET_NAME"
      TMP_BIN="$(mktemp)"
      echo "Downloading latest EcoLLM binary ($ASSET_NAME) from GitHub Releases..."
      if curl -fsSL "$RELEASE_URL" -o "$TMP_BIN" && [[ -s "$TMP_BIN" ]]; then
        chmod +x "$TMP_BIN"
        BIN_TO_RUN="$TMP_BIN"
      else
        rm -f "$TMP_BIN"
        TMP_BIN=""
        echo "Warning: Could not download $RELEASE_URL." >&2
      fi
    fi

    if [[ -z "$BIN_TO_RUN" && -n "$REPO_ROOT" && -f "$REPO_ROOT/Cargo.toml" ]] && command -v cargo >/dev/null 2>&1; then
      build_from_source
      if [[ -n "$BIN_RELEASE" && -x "$BIN_RELEASE" ]]; then
        BIN_TO_RUN="$BIN_RELEASE"
      fi
    fi
  fi
fi

if [[ -z "$BIN_TO_RUN" ]]; then
  echo "EcoLLM binary not found. Wait for a GitHub Release for your OS or install Rust from https://rustup.rs and run with --build." >&2
  exit 1
fi

"$BIN_TO_RUN" "${INIT_ARGS[@]}"

if [[ "$UNINSTALL" -eq 0 ]]; then
  echo ""
  echo "Next steps:"
  echo "  1. Open a NEW terminal (or reload your shell profile), then run: ecollm doctor --e2e"
  echo "  2. In Antigravity IDE, press Ctrl+Shift+P (Cmd+Shift+P on macOS) and run 'Developer: Reload Window'."
fi
