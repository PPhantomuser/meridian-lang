# AGENTS.md — Meridian AI Coding Agent Playbook

This repository is **Meridian** (`.mer` extension) — a statically-typed programming language written in Rust with a VM (`meridian run`) and Cranelift AOT compiler (`meridian build`).

## Fast Verification Loop for AI Agents
Always validate generated `.mer` code with structured JSON diagnostics:
```bash
cargo run -q --bin meridian -- check --ai-diagnostics path/to/file.mer
cargo run -q --bin meridian -- run path/to/file.mer
```

## Exact Meridian Language Rules (`v0.4.0` — Do Not Hallucinate Rust/Python Syntax)
1. **Types:** `Int` (`i64`, used for `arr[i]` indexing) and `Number` (`f64`, used for floats and `for i in 0.0..10.0` ranges) are **strictly distinct** — do not mix `1` and `1.0`. Use `as Int` / `as Number` for explicit casts.
2. **Loops & Ranges:** Use `for x in arr { ... }`, `for ch in "abc" { ... }`, `for i in 0..n { ... }`, or `while i < len(arr) { ... }`. Standalone `Range` expressions outside `for` are rejected with `[MER0164]`.
3. **Closures & Methods:** Closures `|x: Int| -> Int { return x + 1; }` work as values, in `.map(...)`/`.filter(...)`, and in `--target wasm32` (alongside bump-allocated `string_concat`, arrays, structs, enums). On `Option`/`Result`, use `?`, `.unwrap()`, `.unwrap_or(default)`, or exhaustive `match`.
4. **Mutable References & Weak Cycle Helpers:** `*ptr = val;` is supported for `&mut T` references. AOT auto-releases non-escaping fresh string allocations via linear move ownership. Use `weak_new(val)`, `weak_upgrade(w)`, `weak_drop(w)`, and `arc_refcount(val)` for cycle-breaking.
5. **Opt-In Contracts & Effect Annotations (Rattle-Inspired):**
   * Contracts: `fn divide(a: Int, b: Int) -> Int requires b != 0 ensures result * b <= a { return a / b; }` (checked in VM, AOT, and WASM).
   * Effects: `fn fetch(url: String) -> Result<String, String> !net { ... }` (`!fs`, `!net`, `!run`, `!ffi`). Opt-in; when present, callers must declare matching effects (`[MER0160]`).
6. **Collections, Networking & Builtins:**
   * Arrays: `[1, 2, 3]`, `len(arr)`, `array_push(arr, val)`, `array_pop(arr)` -> `Option`.
   * Maps/Sets/Queues: `hashmap_new()`, `hashmap_insert(m, "str_key", val)`, `hashmap_get(m, "str_key")`, `hashset_new()`, `vecdeque_new()`.
   * JSON & Process: `json_parse(s)` returns `Result<..., String>` with real recursive `HashMap`/`Array` values in **both** VM & AOT (`hashmap_get(parsed.unwrap(), "key")`); `process_output(cmd, args)` accepts both `Array<String>` and `VecDeque`.
   * Pure-Rust HTTP/WS/Redis (`--allow-net`): `http_serve_once(addr, status, body)`, `ws_handshake(key)`, `redis_connect(addr)`, `redis_cmd(conn, cmd)`.
   * Strings: `string_split`, `string_contains`, `string_substring(s, start, end)`, `string_trim`, `string_replace`.
   * Math & Assertions: `math_sqrt`, `math_pow`, `math_floor`, `math_ceil`, `assert(cond)`, `assert_eq(a, b)`.
7. **Capabilities & `unsafe`:** Any `read_file`, `file_write`, `read_dir`, `tcp_*`, `http_*`, `redis_*`, `process_output`, or `dl*` call **must** be wrapped in `unsafe { ... }` and executed with `--allow-fs`, `--allow-net`, `--allow-run`, `--allow-ffi`, or `--allow-all`.
8. **Lockfile & Incremental Build Cache:** `Meridian.lock` enforces SHA-256 checksums for reproducible packages (fallback `meridian.lock`). `meridian build` caches compiled `.o` artifacts in `~/.meridian/cache/` keyed by compiler version, target, capability mask, and IR hash.
9. **Compiler Development Rules:**
   * Keep `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` green after every edit.
   * Canonical file extension is `.mer`.
