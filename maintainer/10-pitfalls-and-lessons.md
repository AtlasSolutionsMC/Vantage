# 10 — Pitfalls and Lessons

Real failure modes observed in this project, and how they were handled.
Read this before repeating the same mistakes.

## Build / environment

- **Release LTO OOM**: fat-LTO release builds exceeded memory. Fix: profile
  overrides (LTO off, 16 codegen units, 1 cargo job) — always disclosed in
  reports; the standard profile remains untested until resources allow.
- **Missing `state_id` in tests**: 8 E0063 errors in block test
  initializers after upstream refactors — caught only by all-target clippy,
  not lib tests. Lesson: run `--all-targets`, not just `--lib`.
- **Pre-existing lint/format failures**: workspace fmt fails on 8–10 files
  already broken at the pinned baseline; clippy has pre-existing errors in
  untouched files. Fix: compare against baseline file hashes, report "no new
  failures" rather than claiming clean.
- **`proc-macro-error2` future-compat warning**: Cargo flags it every build;
  recorded, not blocking.
- **CRLF corruption**: Windows-authored scripts broke on Ubuntu → always
  `tr -d "\r"` when piping files over SSH; verify with sha256 both sides.

## Runtime / protocol

- **Missing terrain root cause**: Java assumed delivery while the Rust writer
  reported cancellation — enqueue ≠ delivery. Fix required tracing batch ID,
  interception result, writer completion, outbound order, and client ACK
  separately.
- **Nested batch bug**: serialized enqueueing of complete Java chunk batches
  across direct-teleport and tick paths; a deterministic test reproduced it
  before the fix.
- **Duplicate join event**: manual Java join event duplicated the Rust
  bridge's real one — removed the manual path.
- **World-close leak**: ticking block-entity registry retained vibration
  sources after world close — lifecycle test caught it.
- **`.pck`/chunk world wouldn't load** after a fix → flat-world fly test
  exposed it → spawned 6 Luna agents to investigate rather than guessing.
- **Observer GameTest**: 300/4000 failures at tick 3 powered-state mismatch —
  reproduced identically on pinned baseline → classified pre-existing, not a
  candidate regression; redstone code untouched.
- **ViaVersion can't translate protocol 779** — older-client claims require
  `via-decoder`/`via-encoder` evidence in the live pipeline, not plugin boot.
- **Rollback rehearsal itself failed**: reconstructed master hit
  `NoSuchMethodError` in Paper services discovery; incident binary provenance
  uncertain — recorded honestly instead of papering over.

## Process

- **Rate limits**: weekly window hit 94% — long autonomous verification
  agents can outlive the quota; keep phase gates efficient.
- **Context compaction**: root thread compacted 3+ times (~165M tokens) —
  all durable state lives in files (phase docs, reports, patches, hashes),
  never only in conversation.
- **Agent drift**: 6 `interrupt_agent` calls were needed; briefs must be
  self-contained and scope-bound ("do not test", "do not commit", "stay in
  these files").
- **Trust but verify agents**: worker reports are claims until the
  coordinator re-runs tests and reads the diff. Several agent reports
  explicitly noted "tests await centralized execution" — workers sometimes
  defer running the suite to the coordinator.
- **Don't touch what works**: `ScreenHandlerFactory` ABI change was reverted
  after review; production plugin policy stays unchanged during tests;
  existing server configs were not migrated when the Paper bundle version
  changed.
- **User availability**: the user reviews at phase boundaries, not realtime.
  The coordinator keeps durable reports so review can happen hours later.
