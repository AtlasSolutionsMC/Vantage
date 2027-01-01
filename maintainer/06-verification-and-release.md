# 06 — Verification and Release

## Two kinds of verification

1. **In-line verification** — the worker agent runs focused tests and reports
   counts. The coordinator re-runs them independently before accepting.
2. **Independent verification agent** — a dedicated agent reproduces the
   *entire* matrix from a pinned snapshot. Used at phase gates (4.7.6, and
   currently running for 4.7.7–4.7.9).

## How the verification agent works (observed)

1. **Snapshot, don't trust the tree.** It copies the staged source into a
   private directory and proves byte-for-byte equality ("matched all 150
   staged paths byte-for-byte"), records `staged-patch.sha256`,
   `source-compare.txt`, `status.txt`, `artifact-manifest.sha256`.
2. **Record the environment** in `environment.txt`: Rust/Java versions, cargo
   profile overrides and *why* (memory pressure), seed, ports, auth mode.
3. **Run everything as scripts** — each check is a `.sh`/`.py` file in the
   verification dir (`functional.sh`, `gametest-verify.sh`, `measure.sh`,
   `rollback.py`, ...). Scripts "preserve outputs and refuse to overwrite
   existing run directories"; reruns use a new `PHASE479_RUN_SET` name.
4. **Test both revisions.** The pinned baseline AND the candidate get the
   same matrix, so regressions are attributable. Baseline failures are
   reported as baseline failures (the observer pulse bug failed identically
   on both — "present on the pinned baseline and remains an unresolved
   gameplay issue").
5. **Attempt rollback rehearsal** — reconstruct the previous release,
   boot it against cached runtimes, load plugins, run the probe. Document
   exactly where rehearsal itself fails (`NoSuchMethodError` on Paper
   services discovery was recorded, not hidden).
6. **Measure with discipline** — see `05-build-and-test.md` benchmark
   section. Baseline vs candidate table with % deltas and explicit caveats.
7. **Deliver a verdict**: `REPORT.md` + `*-evidence.zip` + `FINAL_ANSWER`
   message. Verdicts seen: "Release blocked by ..." and conditional passes.

## Release decision criteria (Phase 4.7.6, verbatim intent)

Block release for:

- missing terrain
- duplicate or lost items
- unresolved thread violations
- missing required tests
- unverified forwarding

Require before merge/deploy:

- formatting, Clippy, affected Rust tests **and dependents**, Java Gradle
  tests, release builds
- each matched workload repeated 3× with identical settings
- p50/p95/p99 tick, time-to-first-terrain, chunks/s, CPU, peak RSS, retained
  tasks after unload — raw results **and** baseline deltas
- investigate repeatable regressions before approval
- archive last verified binary + matching plugins + config + pre-upgrade
  world snapshot; rehearse rollback on copies
- independent review + fresh test run

## Failure record format

"Record each failure with revision, scenario, expected and observed results,
trace and retest." Failure reports include log file paths inside the evidence
bundle (`logs/native-embedded-build.log` etc.).

## Known verification traps already encountered

- Test servers must use **loopback ports, offline auth, disposable worlds** —
  and live services are left running/untouched.
- Client shutdown can truncate an in-flight batch; "a dangling final batch
  alone is not classified as a server error."
- ViaVersion 5.13.2 warns it has no compatible translation for protocol 779 —
  plugin boot is not proof of translation; only `via-decoder`/`via-encoder`
  in the live pipeline counts.
- Java transport tests (`VirtualChannelPipelineTest`) are not evidence of
  JVM-to-host native callbacks.
- OS thread count after disconnect is only a *proxy* for retained scheduler
  tasks — say so.
