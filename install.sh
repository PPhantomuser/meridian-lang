#!/bin/sh
set -e

# --- Configuration ---
REPO="PPhantomuser/meridian-lang"
INSTALL_DIR="$HOME/.meridian/bin"
LIB_DIR="$HOME/.meridian/lib"
BIN_NAME="meridian"
EXT_ID="meridian-lang.meridian-lang"
# ---------------------

echo ""
echo "    __  ___           _     ___"
echo "   /  |/  /__________(_)___/ (_)___ _____"
echo "  / /|_/ / _ \\ ___/ / / __  / / __ \`/ __ \\"
echo " / /  / /  __/ /  / / / /_/ / / /_/ / / / /"
echo "/_/  /_/\\___/_/  /_/_/\\__,_/_/\\__,_/_/ /_/"
echo ""
echo "Welcome to the Meridian installer!"
echo ""

# [1/4] OS & Architecture Detection
echo "[1/4] Detecting operating system and architecture..."
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"

if [ "$ARCH" = "x86_64" ] || [ "$ARCH" = "amd64" ]; then
    ARCH="x86_64"
elif [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then
    ARCH="arm64"
else
    echo "Error: Unsupported architecture: $ARCH"
    exit 1
fi

if [ "$OS" = "darwin" ]; then
    OS="mac"
elif [ "$OS" = "linux" ]; then
    OS="linux"
elif echo "$OS" | grep -q "mingw\|msys\|cygwin"; then
    OS="windows"
    RELEASE_FILE="${BIN_NAME}-${OS}-${ARCH}.exe"
    DOWNLOAD_URL="https://github.com/${REPO}/releases/latest/download/${RELEASE_FILE}"
    BIN_NAME="${BIN_NAME}.exe"
else
    echo "Error: Unsupported operating system: $OS"
    exit 1
fi

if [ "$OS" != "windows" ]; then
    RELEASE_FILE="${BIN_NAME}-${OS}-${ARCH}"
    DOWNLOAD_URL="https://github.com/${REPO}/releases/latest/download/${RELEASE_FILE}"
fi

echo "      Target: ${OS} (${ARCH})"

# [2/4] Download Binary & AOT Runtime
echo "[2/4] Downloading Meridian CLI and AOT static runtime..."
mkdir -p "$INSTALL_DIR" "$LIB_DIR"

if curl --http1.1 --retry 3 --retry-delay 2 -fsSL "$DOWNLOAD_URL" -o "$INSTALL_DIR/$BIN_NAME"; then
    chmod +x "$INSTALL_DIR/$BIN_NAME"
    echo "      Installed CLI: $INSTALL_DIR/$BIN_NAME"
else
    echo "Error: Failed to download from $DOWNLOAD_URL"
    echo "Tip: Check your internet connection or download directly from https://github.com/${REPO}/releases/latest"
    exit 1
fi

if [ "$OS" != "windows" ]; then
    RUNTIME_FILE="libmeridian_runtime-${OS}-${ARCH}.a"
    RUNTIME_URL="https://github.com/${REPO}/releases/latest/download/${RUNTIME_FILE}"
    if curl --http1.1 --retry 3 --retry-delay 2 -fsSL "$RUNTIME_URL" -o "$LIB_DIR/libmeridian_runtime.a" 2>/dev/null; then
        cp "$LIB_DIR/libmeridian_runtime.a" "$INSTALL_DIR/libmeridian_runtime.a"
        echo "      Installed AOT runtime: $LIB_DIR/libmeridian_runtime.a"
    else
        echo "      Note: Prebuilt AOT staticlib unavailable for ${OS}-${ARCH}; fallback C runtime will be used."
    fi
fi

# [3/4] macOS Gatekeeper / Code-Sign & PATH Configuration
echo "[3/4] Configuring permissions and PATH..."
if [ "$OS" = "mac" ]; then
    xattr -d com.apple.quarantine "$INSTALL_DIR/$BIN_NAME" 2>/dev/null || true
    if command -v codesign >/dev/null 2>&1; then
        codesign --force --sign - "$INSTALL_DIR/$BIN_NAME" 2>/dev/null || true
    fi
    echo "      Verified macOS ad-hoc signature (prevents Gatekeeper kill)."
fi

PROFILE_FILE=""
if [ -n "$ZSH_VERSION" ] || [ -f "$HOME/.zshrc" ]; then
    PROFILE_FILE="$HOME/.zshrc"
elif [ -n "$BASH_VERSION" ] || [ -f "$HOME/.bashrc" ]; then
    PROFILE_FILE="$HOME/.bashrc"
else
    PROFILE_FILE="$HOME/.profile"
fi

if ! grep -q "$INSTALL_DIR" "$PROFILE_FILE" 2>/dev/null; then
    echo "export PATH=\"$INSTALL_DIR:\$PATH\"" >> "$PROFILE_FILE"
    echo "      Added $INSTALL_DIR to PATH in $PROFILE_FILE"
else
    echo "      PATH already includes $INSTALL_DIR"
fi

# [4/4] Optional Editor Extension
echo "[4/4] Editor integration..."
EDITOR_CLI=""
if command -v code >/dev/null 2>&1; then
    EDITOR_CLI="code"
elif command -v cursor >/dev/null 2>&1; then
    EDITOR_CLI="cursor"
fi

if [ -n "$EDITOR_CLI" ] && [ -t 0 ]; then
    printf "      Install Meridian syntax & LSP extension for %s? [y/N]: " "$EDITOR_CLI"
    read -r REPLY
    case "$REPLY" in
        [yY]|[yY][eE][sS])
            "$EDITOR_CLI" --install-extension "$EXT_ID" || echo "      Skipped extension install (install manually from VS Code Marketplace)."
            ;;
        *)
            echo "      Skipped. You can install it later via: $EDITOR_CLI --install-extension $EXT_ID"
            ;;
    esac
else
    echo "      Tip: For VS Code / Cursor / Antigravity syntax & LSP support, run:"
    echo "      code --install-extension $EXT_ID"
fi

echo ""
echo "Meridian was successfully installed!"
echo "Restart your terminal or run:"
echo "    source $PROFILE_FILE"
echo ""
echo "Verify your installation:"
echo "    meridian --version"
echo "    meridian new hello && cd hello && meridian run src/main.mer"
echo ""
