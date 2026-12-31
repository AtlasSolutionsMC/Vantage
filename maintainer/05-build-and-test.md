# 05 — Build and Test

All heavy work runs on the Ubuntu host (`ssh 192.168.1.106`), never on the
Windows controller. Commands below are the ones actually used, verbatim or
near-verbatim from session logs.

## Environment setup (once per host/session)

```bash
source ~/phase47/env            # or the per-workspace equivalent
export CARGO_BUILD_JOBS=1       # memory-constrained: LTO release needs low parallelism
export RUST_TEST_THREADS=2
```

Observed constraints: release LTO caused memory pressure, so verification
builds used "one Cargo job, debug symbols off, incremental off, release LTO
off, and 16 release codegen units" — and reports always disclose when the
profile differs from default. Rust 1.100.1, OpenJDK 25.0.5.1, Gradle 9.9.3.
`~/.cargo/env` is sourced for rustc. Build artifacts go to
`~/.cache/vantage/` to keep worktrees clean.

## Quality gates (run before reporting done)

```bash
cargo fmt --check                                    # workspace; scoped check on changed files
cargo fmt -p pumpkin-scheduler --check               # per-crate variant also used

cargo clippy --locked --offline --no-deps \
  -p pumpkin-core -p pumpkin-scheduler \
  --lib --message-format short

cargo clippy --locked --lib --all-targets \
  --features rust-embed/debug-embed                  # patchbukkit/rust

(cd patchbukkit/java && ./gradlew --offline --no-daemon \
  --max-workers=2 test jar :patchbukkit-test-plugin:jar)

git diff --check                                     # both staged and unstaged
```

Notes:
- `--locked --offline` is the norm; dependencies are vendored/cached.
- `--no-deps` isolates lint results to first-party code; all-target clippy
  includes test code and has caught real bugs (missing `state_id` initializers).
- Pre-existing failures are recorded, not hidden: "The full workspace format
  check still fails for eight files already present in the pinned baseline's
  ten-file failure set. No new unformatted files were introduced."

## Rust test commands (observed)

```bash
cargo test --locked -p pumpkin-core --lib                     # full lib suite (1,570 tests)
cargo test --locked -p pumpkin-core --lib region_tasks        # focused filter
cargo test --locked -p pumpkin-core --lib -j 5 -- region_tasks world::entity_lifecycle_tests
cargo test --locked -p pumpkin-scheduler --test region_tasks
cargo test --locked -p pumpkin-scheduler --test region_tasks_bench -- --ignored --nocapture
cargo test --release --locked -p pumpkin-world --lib storage_comparison -- --nocapture
cargo test --locked -p pumpkin-world --lib -- generation:: --show-output --test-threads=4
```

Crates tested as a set: `pumpkin-core`, `pumpkin-world`, `pumpkin-scheduler`,
`pumpkin-plugin-api`, `pumpkin-plugin-runtime`, `pumpkin-wasm-host`,
`pumpkin-protocol`, `pumpkin-inventory`, `pumpkin-data`, `pumpkin-nbt`,
`pumpkin-command`, plus `patchbukkit/rust` lib tests.

## Build commands (observed)

```bash
cargo build --locked -p pumpkin --bin pumpkin
cargo build --locked --release -p pumpkin --bin pumpkin
cargo build --locked --release -p pumpkin --no-default-features --features java
cargo build --locked --offline -j 6                          # log to file, tail the end
cargo build --locked -p pumpkin --features rust-embed/debug-embed
```

Heavy output is redirected to log files (`> $d/build.log 2>&1; tail -15`),
never dumped raw into context.

## Runtime testing (the part that matters most)

- **Native protocol probe**: a purpose-built headless Java 26.4.1 protocol
  client (`work/phase472/NativeProbe.java`, ~15 KB) that joins the server,
  decodes chunks, samples collision, ACKs batches, and records movement.
  Runs against bare Pumpkin, PatchBukkit-only, test-plugin, strict Folia
  admission, ViaVersion, and ViaVersion+ViaBackwards configurations.
- **Matrix**: fresh world AND saved world; join → cross view boundary →
  teleport spawn→origin → change dimension → reconnect → restart. Stone and
  glass block samples verified client-side vs server state.
- **GameTests**: datapack-driven tests under
  `assets/tests/datapacks/pumpkin-unit-test/` (e.g. `redstone_observer_*` —
  8 scenarios including chunk-border and clock benches). The observer
  wildcard ran **4,000 repetitions across 4 rotations**.
- **WASM smoke fixture** and **Rust API 19 fixture**: load → schedule →
  cancel → unload → verify zero callbacks after teardown (4-second
  observation window).
- **Java tests**: `ProtocolPluginsLoadTest`, `VirtualChannelPipelineTest`,
  scheduler bridge tests — run isolated because they failed once due to
  initialization order.

## Benchmark methodology (reused every time)

- Same seed, same config, same probe for **baseline and candidate**.
- **3 alternating runs per revision**, compilation stopped during measurement.
- Record: tick p50/p95/p99 (median of last N 100-tick windows, then median
  across runs), first-terrain time, decoded chunks/s, CPU % of one core, peak
  RSS, world allocated bytes/files, OS threads after disconnect.
- Raw logs kept per run (`run-1-100.log` ... `run-3-5000.log`), summarized to
  `results.csv` / `summary.csv` / `results.json`.
- Always state what the numbers **cannot** prove ("short synthetic runs with
  no connected players cannot establish sustained capacity").
