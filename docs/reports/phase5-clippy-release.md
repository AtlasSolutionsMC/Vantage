# Phase 5: Clippy cleanup and release verification

Status: in progress. No release decision has been made.

Baseline: Vantage `4efe5e11670ef75b8f943ee3f0d9194e2f897f22` (current
`origin/master` on December 31, 2026). The historic phase plan mentions 21
diagnostics; this work measures the current baseline before choosing fixes.
The separate Folia plugin worktree is outside this phase.

## Scope

- Fix first-party Clippy diagnostics without changing gameplay, packet
  behavior, plugin contracts, or generated data.
- Check affected crates and their dependents, including test targets.
- Compare optimized baseline and candidate builds on the same machine with
  the existing world-tick and navigation benchmark. Run three alternating
  baseline/candidate pairs per workload and preserve raw results.
- Record build profile overrides, tick p50/p95/p99, process CPU, and memory.
  Report unavailable metrics and baseline failures explicitly.

## Verification

| Check | Result |
| --- | --- |
| Baseline Clippy inventory | 47 unique errors across production and existing test code |
| Candidate Clippy | Run 08 passed all six packages, all targets/features, with zero compiler errors and warnings |
| Formatting and spelling | Workspace format passed; changed-source spelling passed; two pre-existing README spelling findings remain |
| Optimized baseline benchmark build | Corrected build 05 passed, executable pinned, 100-cow smoke passed with 70 ticks per entity |
| Optimized candidate benchmark build | Candidate prebuild 05 passed; comparative measurements pending |
| Affected crate tests and dependents | Nextest run 05: 462 passed; one recursive-dispatch test aborted with stack overflow; suite incomplete |
| Debug server boot and shutdown | Pending |
| Three alternating release benchmark pairs | Pending |
| Independent source review | Review 08 passed all four static review passes on the 32-file patch and matched both benchmark fixtures |
| Final evidence verification | Pending |

Evidence is stored outside the repository in
`%TEMP%/vantage-phase5-main-20261231/`. This snapshot uses branch
`codex/phase5-clippy-release`; verification remains incomplete.

Nextest stopped at
`data::datapack::tests::recurse_through_dispatcher_and_hit_the_depth_limit`
with Windows stack overflow `0xc00000fd`. It reported 462 passed, one failed,
three skipped, and 1,642 tests not run. The failing test has not been compared
against the baseline, so its cause is unverified. All 32 Rust files still
match the source hashes used for the recorded Clippy and test runs.

## Cleanup

The source changes replace redundant closures and string copies, make defaults
explicit, move local constants before statements, and correct linted visibility
and semicolon placement. Existing long lifecycle regressions keep their full
scenarios with local, reasoned line-count expectations. No new tests or generated
data changes are included.

Plain outgoing frame construction now shares a private constructor. Reservation,
prefix/main/extra ordering, cancellation, completion and chunk-batch handling are
preserved. The two world-difficulty helpers become associated functions inside
the crate; all command, server and packet callers are updated, and both public
packet-handler signatures keep their server parameter. No public plugin API or
gameplay change is intended. This is an internal cleanup, so no new vanilla
parity claim is made.

The existing dummy command-source constructor is now public so dependent-crate
tests can use it without initializing private function-return and trace state.
The wasm-host argument regression uses that constructor in place of a stale
struct literal. This is an additive core helper visibility change.

The existing benchmark previously discarded both world-tick futures. Running
its pinned original executable with 100 cows reproduced the existing assertion
failure: zero entity ticks instead of 70. The measurement helper now awaits its
work, and warmup/measured ticks await completion and check scheduler errors.
The same corrected test fixture is applied byte for byte to the pinned baseline
and candidate. The baseline production sources remain unchanged. The original
failed executable and logs are retained and excluded from performance results.

The affected reverse dependency set is `pumpkin-core`, `pumpkin`,
`pumpkin-wasm-host`, `pumpkin-plugin-host`, and `pumpkin-headless-client-bot`.
`pumpkin-scheduler` is included as an additional verification package.

The final Rust patch SHA-256 is
`03b2c368a58d50e205fe5781d6cc00eb38840b2a123c8d57cc7291b26bc7c82a`.
Workspace formatting was rechecked successfully after the final three test
statement corrections. The final verification sequence is recorded in
`verification-pipeline-05.json` in the evidence directory.

## Measurement protocol

Use the existing ignored `ai_benchmark` integration test with 100, 500, 1000 and
5000 cows, three alternating baseline/candidate pairs per size, and four Rayon
threads. Each process measures 50 world ticks after 20 warmup ticks, then three
ground-navigation passes after one warmup pass. Keep immutable executable
copies, hashes, captured Cargo commands, source provenance and per-run raw logs.

Both revisions use optimized Windows MSVC builds with release LTO disabled,
16 codegen units, debug symbols disabled and incremental compilation disabled.
These overrides bound build resource use; this is not the default fat-LTO
production profile.

Tick percentiles use nearest rank within each 50-tick run; p99 is that run's
maximum. Summaries use the median of three per-run values. CPU is measured-phase
process CPU across threads, and memory is Windows working set/private bytes and
lifetime peak working set. Allocation requests are cumulative, not retained
memory. The existing fixture does not fix all world/entity randomness, and it
has no connected players or network/plugin load. Results cannot establish small
deterministic speedups, sustained server capacity or a production release
decision. No numeric pass threshold was specified in the phase plan.
