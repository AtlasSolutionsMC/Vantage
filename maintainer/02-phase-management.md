# 02 — Phase Management

## How phases come to exist

1. The user gives a broad directive ("start developing", "make a big plan",
   "continue to 4.6.6", "order GPT-6 Luna High to do 4.7.7 to 4.7.9").
2. Before writing the plan, the coordinator **checks upstream**: fetch
   `upstream/master`, count ahead/behind (`git rev-list --left-right --count
   master...upstream/master`), and record exact SHAs and the incoming commit
   range. Observed: "Start with Vantage master 8e1292782 ... Pumpkin master
   was 0f2b4d0c0, four incoming commits."
3. The coordinator writes a **phase document** (see format below) containing
   scope, base revision, sub-phases with evidence requirements, and release
   criteria.
4. The same document is stored in **two places**: locally in the chat
   workspace (`Vantage-Phase-4.7.md`) and inside the repo on the Ubuntu host
   (`~/Vantage/patchbukkit/PHASE-4.7.md`), pushed via SSH with `tr -d "\r"`
   (CRLF→LF) and verified by comparing SHA-256 hashes on both sides.
5. Only after the plan is saved does execution begin. The coordinator's own
   summary to the user states this explicitly: "This is planning only. No
   code has been changed and no agents ordered yet."

## Phase numbering observed

- `Phase 1` — initial audit/prune of unused systems.
- `Phase 2` — inventory/item integrity (chest, cake, sleep, containers,
  drag/drop, furnaces, dispensers, recipe book, death handling).
- `Phase 3.x` — block/gameplay parity with Vanilla Java and Paper:
  3.4 redstone ordering, 3.5 piston collision, 3.6 TNT/explosions,
  3.7 fluids/waterlogging.
- `Phase 4.x` — entity AI and spawning: 4.1 target goals, 4.2 navigation,
  4.3 natural spawning, 4.4 brain/sensors, 4.5 villager POI, 4.6
  flying/amphibious navigation, 4.7 spawners/structures, 4.8 collision,
  4.9 AI benchmark, 4.10 memory-leak/entity-unload checks.
- `Phase 5` — Clippy cleanup (21 diagnostics) + release-mode performance
  verification.
- `4.6.x` — follow-up fixes on `feature/folia-native-regions`
  (e.g. 4.6.6 = region dispatch, entity jobs, Java region bridge).
- `4.7.x` — the chunk-delivery/plugin-compatibility/integration program:
  4.7.1 baseline → 4.7.2 reproduce missing terrain (P0) → 4.7.3 delivery
  verification (P0) → 4.7.4 plugin matrix → 4.7.5 upstream integration →
  4.7.6 release decision → then bug-fix sub-phases 4.7.7–4.7.9.

Sub-phases are sequential by default. The user once ordered "make a big plan
3 4 5, review them together when done, then do 6 alone" — parallel work is
allowed only for mutually independent items, and the user explicitly chose
who reviews what.

## Phase document anatomy (from `patchbukkit/PHASE-4.7.md`)

```markdown
# Phase X.Y | <title>

Status: planned. No scenario below is marked as passed. <explicitly deferred scope>

## X.Y.1  <sub-phase title> [(P0)]

<goal + exact procedure + what to record + what NOT to touch>

## X.Y.2 ...

| <matrix dimension> | Required evidence |
| --- | --- |
| <config> | <what must be proven> |

## X.Y.N  Release decision

<gates, metrics to record, explicit blockers, rollback rehearsal,
 "require independent review and a fresh test run before merge">>
```

Notable traits:

- Every sub-phase names **priority** (P0) where relevant.
- Every sub-phase states the **evidence** required, often as a table.
- Hypotheses are written down before investigation ("The leading hypothesis
  is that Java assumes delivery while the Rust writer reports cancellation").
- Deferred scope is named so nobody silently expands it ("Mob spawning,
  structure rules and spawners remain a separate gameplay backlog item").
- Baseline SHAs, patch hashes, tool versions, seed, and SHA-256 of every
  artifact are recorded up front.

## Phase close-out

- A review/report document is produced (e.g. `outputs/Vantage-Phase4.md`,
  `outputs/Vantage-4.6.6-Review.md`, `outputs/Phase479/REPORT-479.md`).
- Status tables track per-item state (done / blocked / deferred).
- The user is asked "where are we" before pausing; work is committed and
  pushed before resting ("commit save for this round before resting").
- Before closing a phase, upstream is re-checked ("before closing phase 3,
  check upstream pumpkin update").
