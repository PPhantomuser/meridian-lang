#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "Building release Meridian compiler & runtime..."
cargo build --release -q --bin meridian -p meridian_cli
cargo build --release -q -p meridian_runtime
MERIDIAN="$ROOT/target/release/meridian"

echo ""
echo "=== Benchmark 1: fib(32) ==="
"$MERIDIAN" build benchmarks/fib.mer >/dev/null
rustc -O benchmarks/fib.rs -o "$ROOT/benchmarks/fib_rs"
echo "--- Meridian AOT ---"
/usr/bin/time -p "$ROOT/benchmarks/fib"
echo "--- Rust (rustc -O) ---"
/usr/bin/time -p "$ROOT/benchmarks/fib_rs"
echo "--- Python 3 ---"
/usr/bin/time -p python3 benchmarks/fib.py
rm -f "$ROOT/benchmarks/fib" "$ROOT/benchmarks/fib.o" "$ROOT/benchmarks/fib_rs" "$ROOT/benchmarks/meridian_runtime.c"

echo ""
echo "=== Benchmark 2: text + JSON (50,000 iterations) ==="
"$MERIDIAN" build benchmarks/text_json.mer >/dev/null
rustc -O benchmarks/text_json.rs -o "$ROOT/benchmarks/text_json_rs"
echo "--- Meridian AOT ---"
/usr/bin/time -p "$ROOT/benchmarks/text_json"
echo "--- Rust (rustc -O) ---"
/usr/bin/time -p "$ROOT/benchmarks/text_json_rs"
echo "--- Python 3 ---"
/usr/bin/time -p python3 benchmarks/text_json.py
rm -f "$ROOT/benchmarks/text_json" "$ROOT/benchmarks/text_json.o" "$ROOT/benchmarks/text_json_rs" "$ROOT/benchmarks/meridian_runtime.c"
