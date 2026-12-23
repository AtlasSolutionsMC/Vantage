# 08 — Infrastructure

## Topology

```
Windows (controller, chat UI)
   │  Codex Desktop app-server + exec-server (cloud env bridge)
   │  ssh -o BatchMode=yes 192.168.1.106
   ▼
Ubuntu build host (alphacomputer@192.168.1.106)
   ├── ~/Vantage               main checkout
   ├── ~/phase47/combined      staged integration worktree
   ├── ~/phase47/{3,4,5}       per-agent parallel worktrees
   ├── ~/phase47/verification/ verification agent workspace
   ├── ~/phase47/env           environment script (sourced before builds)
   └── ~/.cache/vantage/       shared CARGO_TARGET_DIR, logs, compile caches
```

The Codex `exec-server` process connects to
`codex-cloud-environments.chatgpt.com` and executes commands on the remote
environment — that is how Windows-side chat drives the Ubuntu builds.

## Environment rules

- **Source the env script first**: `source ~/phase47/env` (sets rustc via
  `~/.cargo/env`, cargo config, paths).
- **Memory discipline**: `CARGO_BUILD_JOBS=1`, `RUST_TEST_THREADS=2` for
  verification; release LTO is disabled with profile overrides when RAM is
  tight — and the override is always disclosed in reports.
- **Disk discipline**: build output goes to `~/.cache/vantage/`; test-created
  duplicate runtime caches may be removed but their paths/sizes are recorded
  (`removed-duplicate-runtime-caches.json`). The user explicitly ordered
  cache cleanup when migrating Windows→Ubuntu.
- **Loopback only**: all test servers bind loopback with offline auth; ports
  are per-run; worlds are fresh or copies. The production instance and its
  world are never touched.
- **Never mix build outputs**: separate build directories per revision;
  "A rebuilt baseline cannot establish the exact behavior of the deleted
  executable."

## Toolchain (recorded in environment.txt files)

- Rust 1.100.1 (`~/.rustup/toolchains/stable-x86_64-unknown-linux-gnu`)
- OpenJDK 25.0.5.1, Gradle 9.9.3 (offline mode, `--max-workers=2`)
- Java protocol probe compiled against Java 26.4.1 client classes
- Paper bundles cached locally (`work/javalibs/` on Windows side;
  `~/phase47` caches on Ubuntu) — the Java dev bundle moved to
  "Paper 26.4.1 build 81 alpha" mid-project and source defaults were updated
  to match; existing server configs were deliberately NOT changed.

## File transfer patterns

- Reports/plans: written locally, pushed to repo via
  `ssh ... 'cd ~/Vantage && set -C && tr -d "\r" > path'`, integrity-checked
  with `sha256sum` vs local `Get-FileHash`.
- `set -C` (noclobber) prevents overwriting existing remote files.
- Scripts refuse to overwrite existing run directories; reruns get fresh
  `*_RUN_SET` names.

## Windows-side workspace layout (controller)

```
Documents\Codex\2026-12-20\new-chat\
├── outputs\            all reports, CSVs, patches, evidence zips
│   ├── Vantage-*.md    analysis/review/benchmark reports
│   ├── Vantage-Phase*.md / Phase*/REPORT-*.md
│   ├── Vantage-*-verification\   REPORT.md + scripts + evidence.zip
│   └── graph.html / GRAPH_REPORT.md   codebase graph (Grapify)
└── work\               scratch: benchmarks, decompiled refs, probes
    ├── phase4-bench\ phase4-release\     AI benchmark harnesses
    ├── phase472\                        NativeProbe.java protocol client
    ├── pump-bench\                      vanilla Pumpkin checkout for A/B
    ├── javalibs\                        Paper/Java dependency jars
    ├── brain44-*.txt ...                decompiled Vanilla class dumps
    └── regions\                         region API test worlds
```

## Failure modes seen on this infra

- WSL/Ubuntu migration mid-project: toolchain had to be installed
  (`rustup`, missing packages via `apt-cache policy` checks), caches moved,
  Windows cache deleted afterward.
- Memory pressure killed/limited fat-LTO release builds → profile overrides.
- `.pck`/chunk world failed to load after a fix → flat-world fly test exposed
  it → 6 agents were set to investigate.
- CRLF line endings break shell scripts on Ubuntu → `tr -d "\r"` on transfer.
