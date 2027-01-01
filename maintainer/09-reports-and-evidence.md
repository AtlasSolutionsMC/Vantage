# 09 — Reports and Evidence

## Where things live

| Artifact | Location |
|---|---|
| Phase plans | `outputs/Vantage-PhaseX.md` (local) + `patchbukkit/PHASE-X.md` (repo on Ubuntu) |
| Upstream plans | `outputs/Upstream/PLAN.md` |
| Worker reports | agent `FINAL_ANSWER` messages + files under `outputs/` |
| Verification reports | `outputs/<Name>-verification/REPORT.md` or `outputs/Phase479/REPORT-479.md` |
| Evidence bundles | `outputs/*-evidence.zip`, per-run dirs (`runs/`, `logs/`, `gametests/`) |
| Benchmarks | `work/<bench>/run.ps1|.sh`, `results.json`, `summary.csv`, per-run `.log` |
| Patches | `outputs/Vantage-*.patch`, per-agent `N.patch` in phase worktrees |

## Report anatomy (from actual reports)

Every substantial report follows this skeleton:

```markdown
# <Phase/Topic> <verification|review|report>

## Result / Release decision        <- verdict FIRST, even if "Blocked."

## Scope and changes / Scope and reproducibility
- base SHA, staged/unstaged state, patch SHA-256
- what was preserved, what was changed, what was NOT touched

## Build and automated tests          <- table: Check | Result | Log

## Runtime and protocol               <- matrix results, probe evidence

## Measurements / Release measurements <- baseline vs candidate table + caveats

## Blocking findings / Limits         <- numbered, with file:line and log paths

## Reproduction                      <- exact commands to re-run everything

## Rollback rehearsal                <- what was tried, where it failed
```

## Naming conventions observed

- Reports: `Vantage-<Topic>.md` (`Vantage-Engineering-Review.md`,
  `Vantage-Gameplay-Parity.md`, `Vantage-World-Generation.md`,
  `Vantage-Storage-Benchmark.md`).
- Phase docs: `Vantage-Phase4.md`, `PHASE-4.7.md`, `REPORT-479.md`.
- Verification dirs: `Vantage-4.7.6-verification/`, `Phase479/`.
- Evidence: `artifact-manifest.sha256`, `staged-patch.sha256`,
  `environment.txt`, `status.txt`, `source-compare.txt`, `progress.log`,
  `README-EVIDENCE.md`.
- Benchmark outputs: `results.csv`, `summary.csv`, `results.json`,
  `run-N-<size>.log`, `first-run.json`, `environment.txt`.

## Content rules

- **Verdict first**: "Release decision: Blocked." appears before details.
- **Numbers carry units and context**: "Median / P95 for one batch including
  scheduling, 25% cancellation, two drains and cleanup."
- **Every metric is caveated**: what it excludes, what it cannot establish,
  sample sizes ("51 samples per case", "3 runs per revision").
- **Failures are evidence too**: baseline-vs-candidate comparison tables
  show pre-existing bugs failing identically on both revisions.
- **Reproduction section is mandatory** for verification reports — copy-
  pasteable command blocks with env vars (`PHASE479_RUN_SET=...`).
- **Hashes pin everything**: source patch, staged tree, binaries, JARs,
  worlds (seed recorded), configs.

## User-facing summaries (chat, in Thai)

Short, structured, honest: status table → what passed → what's blocked →
what's next → where things are saved (links to report files). The user
communicates in Thai; documents stay English.
