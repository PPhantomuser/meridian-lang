# AGENTS.md — Meridian AI Coding Agent Playbook

This repository is **Meridian** (`.mer` extension) — a statically-typed programming language written in Rust with a VM (`meridian run`) and Cranelift AOT compiler (`meridian build`).

## Fast Verification Loop for AI Agents
Always validate generated `.mer` code with structured JSON diagnostics:
```bash
cargo run -q --bin meridian -- check --ai-diagnostics path/to/file.mer
cargo run -q --bin meridian -- run path/to/file.mer
```

## Exact Meridian Language Rules (Do Not Hallucinate Rust/Python Syntax)
1. **Types:** `Int` (`i64`, used for `arr[i]` indexing) and `Number` (`f64`, used for floats and `for i in 0.0..10.0` ranges) are **strictly distinct** — do not mix `1` and `1.0`.
2. **Loops:** Use `while i < len(arr) { ... }` with `Int` for array traversal; `for i in start..end` currently only supports `Range`.
3. **No Closures Yet:** Do not emit `|x| ...` lambdas or call expressions on non-identifiers.
4. **Collections & Builtins:**
   * Arrays: `[1, 2, 3]`, `len(arr)`, `array_push(arr, val)`, `array_pop(arr)` -> `Option`.
   * Maps/Sets/Queues: `hashmap_new()`, `hashmap_insert(m, "str_key", val)`, `hashmap_get(m, "str_key")`, `hashset_new()`, `vecdeque_new()`.
   * Strings: `string_split`, `string_contains`, `string_substring`, `string_trim`, `string_replace`.
   * Math: `math_sqrt`, `math_pow`, `math_floor`, `math_ceil`.
   * Assertions: `assert(cond)`, `assert_eq(a, b)`.
5. **Capabilities & `unsafe`:** Any `read_file`, `file_write`, `read_dir`, `tcp_*`, `process_output`, or `dl*` call **must** be wrapped in `unsafe { ... }` and executed with `--allow-fs`, `--allow-net`, `--allow-run`, `--allow-ffi`, or `--allow-all`.
6. **Compiler Development Rules:**
   * Keep `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` green after every edit.
   * Canonical file extension is `.mer`.
