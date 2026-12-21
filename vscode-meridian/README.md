# Meridian Language Support (`v0.4.0`)

Official VS Code, Cursor, Antigravity, and Open VSX extension for the **[Meridian](https://meridian-lang.vercel.app)** programming language (`.mer`).

## Features

- **Full Syntax Highlighting (`.mer` / `.mr`):**
  - Static types (`Int`, `Number`, `String`, `Bool`, `Option`, `Result`, `HashMap`, `HashSet`, `VecDeque`, `Future`)
  - Interpolated f-strings (`f"Hello {name}"`), tuples, closures (`|x: Int| -> Int { ... }`), and numeric casts (`as`)
  - Capability-sandboxed system APIs (`http_get`, `http_post`, `http_serve_once`, `ws_handshake`, `redis_connect`, `redis_cmd`, `weak_new`, `weak_upgrade`, `weak_drop`, `arc_refcount`, `sqlite_open`, `sqlite_exec`, `sqlite_query`, `sha256`, `hmac_sha256`, `uuid_v4`, `spawn_thread`, `channel_new`, `send`, `recv`, `py_eval`, `py_call`, `regex_*`, `time_*`)
  - Opt-in contracts (`requires`, `ensures`, `result`) & function-level effect tags (`!fs`, `!net`, `!run`, `!ffi`)
- **Code Snippets:** Type `fn`, `main`, `struct`, `enum`, `match`, `test`, `unsafe`, `thread`, `http`, or `sqlite` for instant boilerplate.
- **Debugger (DAP) & Language Server (LSP):**
  - Run `meridian lsp` for diagnostics, hover, and completion.
  - Run `meridian dap` for source-level breakpoints, stack traces, variable inspection, and stepping.

## Quick Start

Install the Meridian CLI:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://meridian-lang.vercel.app/install.sh | sh
```

Create a `hello.mer` file:

```mer
fn main() {
    let name = "Meridian";
    print(f"Hello, {name}!");
}
```

Run or compile natively with Cranelift AOT (or WebAssembly):

```sh
meridian run hello.mer
meridian build hello.mer
meridian build --target wasm32 hello.mer
```

## Links

- **Website:** https://meridian-lang.vercel.app
- **GitHub:** https://github.com/PPhantomuser/meridian-lang
- **AI Agent Skill (`SKILL.md`):** https://meridian-lang.vercel.app/skill/SKILL.md
