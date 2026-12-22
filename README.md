<div align="center">
  <img src="meridian_logo/logo.svg" alt="Meridian Logo" width="180" />
  <h1>Meridian</h1>
  <p><strong>A statically-typed, capability-sandboxed programming language designed for both human engineers and AI agents.</strong></p>

  [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
  [![Build Status](https://img.shields.io/badge/build-passing-brightgreen.svg)](https://github.com/PPhantomuser/meridian-lang/actions)
  [![Version](https://img.shields.io/badge/version-v0.4.0-orange.svg)](https://github.com/PPhantomuser/meridian-lang/releases/tag/v0.4.0)
  [![VS Code Marketplace](https://img.shields.io/badge/VS%20Code-meridian--lang-007ACC.svg)](https://marketplace.visualstudio.com/items?itemName=RAJATBHURE.meridian-lang)
  [![Open VSX](https://img.shields.io/badge/Open%20VSX-meridian--lang-purple.svg)](https://open-vsx.org/extension/RAJATBHURE/meridian-lang)

  **[Website & Docs](https://meridian-lang.vercel.app)** · **[Releases](https://github.com/PPhantomuser/meridian-lang/releases)** · **[AI Agent Skill (`SKILL.md`)](https://meridian-lang.vercel.app/skill/SKILL.md)** · **[Playbook (`AGENTS.md`)](AGENTS.md)**
</div>

---

## Why Meridian?

Meridian combines **Python-like ergonomics** with **static type safety, native performance, and explicit capability gating**. It ships as a single lightweight Rust toolchain with a bytecode VM (`meridian run`), a Cranelift Ahead-of-Time (AOT) native compiler (`meridian build`), and a WebAssembly backend (`--target wasm32`).

### Key Features (`v0.4.0`)
* **Strict Static Typing:** Distinct `Int` (`i64`) and `Number` (`f64`) types with explicit `as` casts, generics, `struct`/`enum`/`trait`/`impl`, exhaustive `match`, `Option`/`Result`, `?` error propagation, closures, and `&mut T` dereference assignment (`*ptr = val`).
* **Dual Execution & `wasm32`:** Run immediately on the bytecode VM (`meridian run`), compile to native executables via Cranelift AOT (`meridian build`, with incremental `.o` build caching in `~/.meridian/cache/`), or target `--target wasm32` with bump-allocated strings and funcref closures.
* **Default-Deny Capability Gating:** Filesystem, network, subprocess, and FFI calls require explicit `unsafe { ... }` blocks and matching runtime flags (`--allow-fs`, `--allow-net`, `--allow-run`, `--allow-ffi`, or `--allow-all`).
* **Opt-In Contracts & Effect Annotations:** Support for `requires`/`ensures` contracts (checked in VM, AOT, and WASM) and function-level effects (`!fs`, `!net`, `!run`, `!ffi`).
* **ARC Memory Management:** Predictable, GC-pause-free reference counting with a linear-move AOT auto-release pass for non-escaping fresh string allocations, plus `weak_new`/`weak_upgrade`/`weak_drop` and `arc_refcount` cycle-breaking helpers.
* **AI-Agent Native Tooling:** `--ai-diagnostics` emits compact structured JSON errors (`MERxxxx` codes, spans, hints) designed for coding agents, paired with `AGENTS.md` and `SKILL.md`.
* **Built-In Batteries & Reproducible Packages:** Recursive `json_parse` (VM + AOT parity), pure-Rust HTTP/1.1, WebSocket (`ws_handshake`), and Redis RESP2 client primitives, SQLite, crypto, regex, threads/channels, Python/C FFI, plus `Meridian.toml` and SHA-256-verified `Meridian.lock`.
* **Full Developer Toolchain:** CLI, REPL, formatter (`fmt`), linter (`lint`), test runner (`test`), LSP server (`lsp`), DAP debugger (`dap`), Tree-sitter grammar (`tree-sitter-meridian/`), and VS Code / Open VSX extension (`vscode-meridian/`).

---

## Code Example

```meridian
fn divide(a: Int, b: Int) -> Int requires b != 0 ensures result * b <= a {
    return a / b;
}

let nums = [10, 20, 30];
let mut sum: Int = 0;
for n in nums {
    sum = sum + n;
}

let avg = divide(sum, len(nums));
print avg; // 20
```

---

## `v0.4.0` Highlights (Apple Silicon Benchmarks)

From the [`v0.4.0` release](https://github.com/PPhantomuser/meridian-lang/releases/tag/v0.4.0):

* **AOT auto-release peak RSS (`500K` string-concat loop):** `18.1 MB` → `2.03 MB` (`8.5×` lower)
* **Compile time:** `50.8 ms` (`1.86×` faster than `rustc -O`)
* **`fib(38)`:** `195.2 ms` (`1.5×` faster than Node, `12.5×` faster than Python `3.14`)
* **`10M f64` loop:** `40.8 ms` (`22.8×` faster than Python)
* **AI diagnostic JSON (`--ai-diagnostics`):** `268 B` (`9.6×` smaller than `rustc`)

---

## Architecture (14 Rust Workspace Crates)

The compiler toolchain lives under `crates/`:

| Crate | Description |
| :--- | :--- |
| `crates/lexer` | Tokenizes `.mer` source code into a token stream |
| `crates/ast` | AST nodes, types, patterns, and generic definitions |
| `crates/parser` | Recursive-descent / Pratt parser for Meridian syntax |
| `crates/diagnostics` | `MERxxxx` error codes, source spans, and `--ai-diagnostics` JSON output |
| `crates/semantic` | Type checking, borrow checking, contracts, effects, and capability checks |
| `crates/ir` | Lowers AST into Meridian register-based bytecode IR |
| `crates/vm` | Bytecode VM powering `meridian run`, `meridian test`, `repl`, and `dap` |
| `crates/stdlib` | VM native builtins (collections, JSON, HTTP/WS/Redis, crypto, FFI, regex, time) |
| `crates/runtime` | C-ABI static runtime (`libmeridian_runtime.a`) for Cranelift AOT binaries |
| `crates/backend-cranelift` | Cranelift AOT native compiler and `--target wasm32` backend |
| `crates/fmt` | Source code formatter (`meridian fmt`) |
| `crates/lint` | Static linter (`meridian lint`) |
| `crates/lsp` | Language Server Protocol implementation (`meridian lsp`) |
| `crates/cli` | `meridian` CLI (`new`, `check`, `run`, `build`, `test`, `fmt`, `lint`, `repl`, `lsp`, `dap`, `pkg`, `audit`) |

### Standard Library Packages (`std/`)
`meridian-agent` · `meridian-cli` · `meridian-core` · `meridian-ffi` · `meridian-math` · `meridian-py` · `meridian-regex` · `meridian-std` · `meridian-time` · `meridian-web`

---

## Getting Started

### Quick Install (Prebuilt Binary)
```sh
curl --proto '=https' --tlsv1.2 -sSf https://meridian-lang.vercel.app/install.sh | sh
```

Prebuilt binaries for Linux (`x86_64`), macOS (`arm64` / `x86_64`, binary + `.pkg`), and Windows (`x86_64`) are also available on [GitHub Releases](https://github.com/PPhantomuser/meridian-lang/releases).

### Build from Source
Requires the [Rust toolchain](https://sh.rustup.rs):
```sh
git clone https://github.com/PPhantomuser/meridian-lang.git
cd meridian-lang
cargo build --release
```

### Run & Compile
```sh
# Validate with structured JSON diagnostics (for AI agents / tooling)
cargo run -q --bin meridian -- check --ai-diagnostics examples/hello.mer

# Run on the VM
cargo run -q --bin meridian -- run examples/hello.mer

# Compile to a native executable via Cranelift AOT
cargo run -q --bin meridian -- build examples/hello.mer

# Compile to WebAssembly
cargo run -q --bin meridian -- build --target wasm32 examples/hello.mer
```

---

## Documentation & Editor Support

* [Meridian Language Guide](docs/MERIDIAN_LANGUAGE_GUIDE.md)
* [Meridian Playbook](docs/MERIDIAN_PLAYBOOK.md)
* [Compiler Architecture](docs/compiler-architecture.md)
* [Runtime Memory Model](docs/runtime-memory-model.md)
* [AI Coding Agent Playbook (`AGENTS.md`)](AGENTS.md)
* [Contributing](CONTRIBUTING.md) · [Governance](GOVERNANCE.md) · [Security](SECURITY.md)
* Editor Extension: [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=RAJATBHURE.meridian-lang) · [Open VSX](https://open-vsx.org/extension/RAJATBHURE/meridian-lang)

---

## License

MIT License — see [LICENSE](LICENSE) for details.
