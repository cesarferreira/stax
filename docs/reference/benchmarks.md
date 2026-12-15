# Benchmarks

Absolute times vary by repo and machine. These `hyperfine` samples were captured in this repo.

## Monorepo workflow

Build a release binary, then run the standalone Python 3.9+ benchmark with its absolute path:

```bash
cargo build --release --bin stax
python3 scripts/benchmark-monorepo.py --bin "${CARGO_TARGET_DIR:-target}/release/stax" \
  --files 150000 --refs 45000 --depth 100 --stack 5 --worktrees 2 --runs 5
```

The fixture uses a temporary directory and a file-only remote, not your checkout or a forge.
Each additional worktree checks out another copy of the files. Start with the smaller defaults
if space is limited. The first round warms the fixture; later rounds report median wall time
and traced Git call counts. Only status caches are cleared for the cold status sample.
Submit pushes locally without PR creation. Sync uses an up-to-date trunk. The synthetic
refs share a tip, so this measures ref volume, not a production object graph.

## Status scaling

For repeatable scaling measurements, build 10/100/500-branch fixtures and
benchmark `status --json` with cold caches, warm caches, and one changed tip:

```bash
make benchmark-status
```

Results are written as Hyperfine JSON under `target/benchmarks/`. Override the
defaults with `STAX_BENCH_STACK_SIZES="10 25"`, `STAX_BENCH_RUNS=20`, or
`STAX_BENCH_BIN=/path/to/stax`. Set `STAX_BENCH_LAYOUT=fanout` for sibling
branches instead of a chain, and `STAX_BENCH_TRUNK_DEPTH=1000` for deeper
history. Result names include layout, depth, size, and cache condition.
Use global `--trace` on any normal command to
print each instrumented Git subprocess plus total Git and wall time. This
includes batched diff statistics, patch-ID scans and branch classification.
Trace output goes to stderr and does not include stdin payloads. Counts cover
instrumented commands, not Git processes launched by hooks or external tools:

```bash
st --trace status --json >/dev/null
```

| Command | [stax](https://github.com/cesarferreira/stax) | [freephite](https://github.com/bradymadden97/freephite) | [graphite](https://github.com/withgraphite/graphite-cli) |
|---|---:|---:|---:|
| `ls` | **11.2 ms** | 2.413 s | 783.3 ms |
| `rs` | **2.807 s** | 6.769 s | — |

```text
  ls — mean execution time (lower is better)

  stax       ▏                                                   11.2 ms
  graphite   ████████████████                                    783.3 ms
  freephite  ██████████████████████████████████████████████████  2.413 s
             ┬─────────┬─────────┬─────────┬─────────┬─────────┬
             0        500      1000      1500      2000      2500 ms
```

`gt sync` was not captured, so the `rs` row has no Graphite comparison.

**Summary**

- `st ls` was ~**214.76×** faster than `fp ls`
- `st ls` was ~**69.72×** faster than `gt ls`
- `st rs` was ~**2.41×** faster than `fp rs`

## `ls`

```bash
hyperfine 'stax ls' 'fp ls' 'gt ls' --warmup 5
```

```text
Benchmark 1: stax ls
  Time (mean ± σ):      11.2 ms ±   0.8 ms    [User: 13.8 ms, System: 11.0 ms]
  Range (min … max):     9.7 ms …  13.9 ms    174 runs

Benchmark 2: fp ls
  Time (mean ± σ):      2.413 s ±  0.011 s    [User: 0.406 s, System: 0.250 s]
  Range (min … max):    2.396 s …  2.427 s    10 runs

Benchmark 3: gt ls
  Time (mean ± σ):     783.3 ms ±  38.0 ms    [User: 223.6 ms, System: 71.3 ms]
  Range (min … max):   749.5 ms … 835.8 ms    10 runs

Summary
  stax ls ran
   69.72 ± 6.02 times faster than gt ls
   214.76 ± 15.35 times faster than fp ls
```

## `rs`

```bash
hyperfine 'stax rs' 'fp rs'
```

```text
Benchmark 1: stax rs
  Time (mean ± σ):      2.807 s ±  0.129 s    [User: 0.365 s, System: 0.361 s]
  Range (min … max):    2.543 s …  3.006 s    10 runs

Benchmark 2: fp rs
  Time (mean ± σ):      6.769 s ±  0.717 s    [User: 0.673 s, System: 0.981 s]
  Range (min … max):    6.038 s …  7.824 s    10 runs

Summary
  stax rs ran
    2.41 ± 0.28 times faster than fp rs
```
