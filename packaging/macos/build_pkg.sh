#!/bin/bash
set -euo pipefail

# Build a guided macOS .pkg installer for Meridian (Introduction, Read Me, MIT License, Install, Summary)
# Usage: ./packaging/macos/build_pkg.sh [version] [binary_path] [runtime_lib_path] [output_pkg]

VERSION="${1:-0.2.2}"
BIN_PATH="${2:-target/release/meridian}"
LIB_PATH="${3:-target/release/libmeridian_runtime.a}"
OUT_PKG="${4:-target/meridian-${VERSION}-macos.pkg}"

if [ ! -f "$BIN_PATH" ]; then
    echo "Error: Meridian binary not found at $BIN_PATH"
    exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

PKG_ROOT="$WORK_DIR/root"
RES_DIR="$WORK_DIR/resources"
mkdir -p "$PKG_ROOT/usr/local/bin" "$PKG_ROOT/usr/local/lib/meridian" "$RES_DIR"

cp "$BIN_PATH" "$PKG_ROOT/usr/local/bin/meridian"
chmod 755 "$PKG_ROOT/usr/local/bin/meridian"
if command -v codesign >/dev/null 2>&1; then
    codesign --force --sign - "$PKG_ROOT/usr/local/bin/meridian" 2>/dev/null || true
fi

if [ -f "$LIB_PATH" ]; then
    cp "$LIB_PATH" "$PKG_ROOT/usr/local/lib/meridian/libmeridian_runtime.a"
    chmod 644 "$PKG_ROOT/usr/local/lib/meridian/libmeridian_runtime.a"
fi

cat > "$RES_DIR/welcome.html" <<EOF
<!DOCTYPE html>
<html>
<body style="font-family: -apple-system, BlinkMacSystemFont, sans-serif; line-height: 1.5;">
  <h2>Welcome to the Meridian ${VERSION} Installer</h2>
  <p>This installer sets up the <strong>Meridian</strong> compiler, bytecode VM, Cranelift AOT compiler, LSP server, and package manager on your Mac.</p>
  <ul>
    <li><code>/usr/local/bin/meridian</code> &mdash; Meridian CLI, VM, AOT compiler, and LSP</li>
    <li><code>/usr/local/lib/meridian/libmeridian_runtime.a</code> &mdash; Standalone AOT static runtime library</li>
  </ul>
  <p>Click <strong>Continue</strong> to review important setup notes and the MIT license.</p>
</body>
</html>
EOF

cat > "$RES_DIR/readme.html" <<EOF
<!DOCTYPE html>
<html>
<body style="font-family: -apple-system, BlinkMacSystemFont, sans-serif; line-height: 1.5;">
  <h3>Important Information</h3>
  <p><strong>1. Verify in Terminal:</strong><br/><code>meridian --version</code></p>
  <p><strong>2. Create and Run a Project:</strong><br/>
  <code>meridian new my_app &amp;&amp; cd my_app &amp;&amp; meridian run src/main.mer</code></p>
  <p><strong>3. Compile to Native Binary:</strong><br/>
  <code>meridian build src/main.mer &amp;&amp; ./main</code></p>
  <p><strong>4. Editor Extension (VS Code / Cursor / Antigravity):</strong><br/>
  <code>code --install-extension meridian-lang.meridian-lang</code></p>
</body>
</html>
EOF

cat > "$RES_DIR/license.txt" <<'EOF'
MIT License

Copyright (c) 2026 Meridian Language Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
EOF

cat > "$RES_DIR/conclusion.html" <<EOF
<!DOCTYPE html>
<html>
<body style="font-family: -apple-system, BlinkMacSystemFont, sans-serif; line-height: 1.5;">
  <h2>Meridian ${VERSION} is Ready</h2>
  <p>Open a new Terminal window and run:</p>
  <pre>meridian --version</pre>
  <p>To enable syntax highlighting and LSP diagnostics in VS Code or Cursor, run:</p>
  <pre>code --install-extension meridian-lang.meridian-lang</pre>
</body>
</html>
EOF

COMPONENT_PKG="$WORK_DIR/meridian-component.pkg"
pkgbuild \
    --root "$PKG_ROOT" \
    --identifier "org.meridian-lang.cli" \
    --version "$VERSION" \
    --install-location "/" \
    "$COMPONENT_PKG"

cat > "$WORK_DIR/distribution.xml" <<EOF
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
    <title>Meridian ${VERSION}</title>
    <organization>org.meridian-lang</organization>
    <domains enable_localSystem="true"/>
    <options customize="never" require-scripts="false" hostArchitectures="arm64,x86_64"/>
    <welcome file="welcome.html" mime-type="text/html"/>
    <readme file="readme.html" mime-type="text/html"/>
    <license file="license.txt" mime-type="text/plain"/>
    <conclusion file="conclusion.html" mime-type="text/html"/>
    <choices-outline>
        <line choice="default">
            <line choice="org.meridian-lang.cli"/>
        </line>
    </choices-outline>
    <choice id="default"/>
    <choice id="org.meridian-lang.cli" visible="false">
        <pkg-ref id="org.meridian-lang.cli"/>
    </choice>
    <pkg-ref id="org.meridian-lang.cli" version="${VERSION}" onConclusion="none">meridian-component.pkg</pkg-ref>
</installer-gui-script>
EOF

mkdir -p "$(dirname "$OUT_PKG")"
productbuild \
    --distribution "$WORK_DIR/distribution.xml" \
    --resources "$RES_DIR" \
    --package-path "$WORK_DIR" \
    "$OUT_PKG"

echo "Built guided macOS installer: $OUT_PKG"
