# Meridian Playbook (Humans & DSA Guide)

Welcome to **Meridian** (`.mer`) — a statically-typed language with Python-like readability, Rust-like compile-time safety, Automatic Reference Counting (ARC), a fast VM (`meridian run`), and Cranelift native compilation (`meridian build`).

---

## 1. Quick Start

```bash
meridian new my_app
cd my_app
meridian run          # Runs via the VM
meridian build        # Compiles to a native executable
meridian repl         # Interactive playground
meridian test file.mer
```

---

## 2. Core Syntax Cheat Sheet

### Variables & Types (`Int` vs `Number`)
* `Int`: 64-bit signed integer (`42`, `0xFF`, `1_000`) — **use `Int` for array indices (`arr[i]`) and counters**.
* `Number`: 64-bit float (`3.14`, `1.0`) — **use `Number` for decimal math and `0.0..10.0` range loops**.
* `String`, `Bool` (`true`/`false`), `Unit`.

```meridian
let name: String = "Meridian";
let mut count: Int = 0;
let pi: Number = 3.14;
```

### Functions, Structs, Enums & `match`
```meridian
struct Point { x: Number, y: Number }

impl Point {
    fn sum(self) -> Number {
        self.x + self.y
    }
}

enum Status { Active, Inactive }

fn main() {
    let p = Point { x: 1.5, y: 2.5 };
    print p.sum();

    let s = Status::Active;
    match s {
        Status::Active => { print "on"; }
        Status::Inactive => { print "off"; }
    }
}
main();
```

---

## 3. DSA Playbook in Meridian

### Dynamic Arrays (Stacks & Lists)
Use `len`, `array_push`, `array_pop`, and `while` loops with `Int` indices:

```meridian
fn main() {
    let mut stack = [10, 20];
    array_push(stack, 30);
    assert_eq(len(stack), 3);

    let mut i: Int = 0;
    while i < len(stack) {
        print stack[i];
        i = i + 1;
    }

    let top = array_pop(stack);
    match top {
        Option::Some(v) => { print v; }
        Option::None => { print 0; }
    }
}
main();
```

### HashMap, HashSet & VecDeque (BFS / Caching)
*(Note: `HashMap` and `HashSet` currently take `String` keys.)*

```meridian
fn main() {
    let m: HashMap = hashmap_new();
    hashmap_insert(m, "apple", 3);
    let count = hashmap_get(m, "apple");

    let q: VecDeque = vecdeque_new();
    vecdeque_push_back(q, 1);
    let front = vecdeque_pop_front(q);
    print len(q);
}
main();
```

### Math & String Helpers
* Math: `math_sqrt(x)`, `math_pow(b, e)`, `math_floor(x)`, `math_ceil(x)`
* Strings: `string_split(s, delim)`, `string_contains(s, pat)`, `string_substring(s, start, end)`, `string_trim(s)`, `string_replace(s, from, to)`

---

## 4. Capability Sandboxing (Security by Default)
System calls require **both** an `unsafe { ... }` block **and** the matching CLI flag (enforced at compile time and runtime):
* Filesystem (`read_file`, `file_write`, `read_dir`, etc.) → `--allow-fs`
* Network (`tcp_bind`, `tcp_accept`, etc.) → `--allow-net`
* Processes (`process_output`) → `--allow-run`
* Native FFI (`dlopen`, `dlsym`, `dlcall`) → `--allow-ffi`
* Everything → `--allow-all`
