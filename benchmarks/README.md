# Meridian Benchmarks

Reproducible benchmarks comparing **Meridian AOT** (`meridian build`), **Meridian VM** (`meridian run`, debug build), and **Python 3**.

## `fib(32)` (`2178309`)

| Runtime | Output | User CPU | Real Time |
| :--- | :--- | :---: | :---: |
| **Meridian AOT (`meridian build`)** | `2178309` | **0.17s** | 0.56s *(includes macOS first-run binary check)* |
| **Python 3** | `2178309` | 0.21s | 0.33s |
| **Meridian VM (debug `meridian run`)** | `2178309` | 32.01s | 33.67s |

## How to Run
```bash
cargo build --release --bin meridian
./target/release/meridian build benchmarks/fib.mer
/usr/bin/time -p ./benchmarks/fib
/usr/bin/time -p python3 benchmarks/fib.py
```
