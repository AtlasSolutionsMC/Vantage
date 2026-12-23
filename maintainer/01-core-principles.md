# 01 — Core Principles

These are the working agreements actually enforced throughout the session.
They override convenience: when speed and evidence conflict, evidence wins.

## 1. Evidence over claims

- Every behavior change must cite its reference: decompiled **Vanilla Java**
  classes (saved as text dumps under `work/`, e.g. `brain44-Brain.txt`,
  `brain44-Sensor.txt`) and/or **Paper patches**. Agent reports literally say
  "Compared Vanilla `PistonBaseBlock`, `PistonStructureResolver` ... with
  Paper's piston patches."
- A test passing is not proof of parity. Reports distinguish "tests cover X"
  from "live client behavior unverified" every single time.
- Enqueue is not delivery. The Phase 4.7 plan states it explicitly: "Enqueue
  alone cannot prove delivery. Assert one start, each intended chunk once, one
  finish with the actual count and a matching ACK."

## 2. Reproduce before fixing

- "Add a failing regression test before changing the implementation." (Phase
  4.7.2 plan.) The observer GameTest failure was reproduced on **both** the
  pinned baseline and the candidate before being classified as pre-existing.
- Investigate the leading hypothesis first; if it does not reproduce, inspect
  the next layer (pipeline activation, codec errors, ACK progress) before
  picking a fix.

## 3. One change at a time

- "Run one change at a time. Review and rerun each change before proceeding."
- Parallel agents are only used for **independent** workstreams; their outputs
  are kept as separate `.patch` files and combined deliberately (see
  `03-agent-orchestration.md`).

## 4. Preserve the baseline; never touch production

- The live server instance and its world are never modified. All runtime
  tests use loopback ports, offline auth, disposable fresh worlds or copies of
  a saved world.
- "The private source copy matched all 150 staged paths byte-for-byte. The
  original worktree retained its original status." Verification runs against
  copies, and artifact hashes (`artifact-manifest.sha256`,
  `staged-patch.sha256`) pin exactly what was tested.
- A rebuilt binary cannot prove the behavior of a deleted one — incident
  artifacts are preserved separately for comparison.

## 5. Honesty about limits is mandatory

Every report ends with what was **not** done. Observed phrasings:

- "No commits or live tests."
- "Paper's configurable collision caps and Bukkit collision exemptions remain
  outside this change."
- "These are short synthetic runs ... They cannot establish sustained server
  capacity, long-term memory stability or a speedup attributable to the lint
  cleanup."
- "A rejected plugin is an admission result, never a successful packet test."

## 6. Release is gated, not assumed

Phase 4.7.6 defines explicit **blockers**: missing terrain, duplicate or lost
items, unresolved thread violations, missing required tests, unverified
forwarding. Rollback is rehearsed on copies before merge. Independent review
plus a fresh test run is required before merge or deployment.

## 7. Durability of knowledge

- Plans and reports are written to files (`outputs/`, `patchbukkit/PHASE-*.md`)
  so they survive context compaction — the session compacted 3+ times and kept
  working because state lives in files, not memory.
- User-facing chat is Thai; all documents, code comments, and reports are
  English.
