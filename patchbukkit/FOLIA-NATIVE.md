# Folia-Native Plugin Scheduling — Design

Goal: run Folia-scheduler plugin tasks on Vantage's native parallel tick
(entity islands) instead of the headless Paper main-thread heartbeat,
so `folia-supported` plugins get region-parallel execution.

## Current state (verified on Ubuntu, 2026-12-22)

- PatchBukkit is vendored in `patchbukkit/` and runs a headless Paper
  26.3 server inside an embedded JVM (Java 25+ required).
- `require-folia-support = true` (default) skips jars that do not
  declare `folia-supported: true` in `plugin.yml`/`paper-plugin.yml`.
- All four Folia schedulers already execute correctly in compat mode:
  `AsyncScheduler`, `GlobalRegionScheduler`, `RegionScheduler`
  (`run`/`runDelayed`), `EntityScheduler` — conformance tests in
  `patchbukkit/java/patchbukkit-test-plugin/.../FoliaSchedulerTests.java`
  pass 5/5. They run serialized on the JVM worker thread.
- Plugin **event handlers already run natively in parallel**:
  `fire_event_direct` attaches the calling OS thread to the JVM and
  fires the Bukkit event in place. During `World::tick` island
  `par_iter`, entity events reach plugins on rayon worker threads.

## Architecture constraint

The embedded JVM is thread-safe for *attached* threads (JNI
`AttachCurrentThread`), but Paper/CraftBukkit internals were written
for a single main thread. Folia plugins are written assuming region
confinement, so confined parallel execution is API-legal; unconfined
shared-state access remains the plugin's responsibility, exactly as
on real Folia.

## Proposed design: region tasks inside island ticks

```
Plugin calls RegionScheduler.run(plugin, location, task)
        │
        ▼  (Java, patched FoliaRegionScheduler bridge)
JNI export: schedule_region_task(world, region_key, delay_ticks, task_id)
        │
        ▼  (patchbukkit rust)
RegionTaskQueue { world -> BTreeMap<region, VecDeque<Task>> }
        │
        ▼  (Vantage core hook, see "Open work")
During World::tick island par_iter:
  for each island:
      regions = regions intersecting island AABB
      drain RegionTaskQueue[regions] on this rayon thread
      → JNI attach → execute Java task in place
        │
        ▼
Task runs on the island's rayon worker = native parallel execution
```

Region mapping: adopt Folia-style fixed regions (e.g. 8×8 chunk
regions per world). Each island computes its AABB from member entity
positions; tasks for regions inside that AABB drain on that island's
thread. Islands without region tasks cost one hashmap lookup.

EntityScheduler maps the same way keyed by entity → its island.
GlobalRegionScheduler/AsyncScheduler stay on existing paths
(global tick / JVM async pool) — they are not region-confined by
contract.

## Open work (phases)

1. **Proto/FFI**: add `RegionTaskRequest`/`RegionTaskResponse` to
   `patchbukkit/proto` and a JNI export for scheduling/cancelling.
2. **Java bridge**: patch `FoliaRegionScheduler`/`EntityScheduler`
   (BridgePatcher already rewrites Paper classes) to enqueue into the
   new FFI instead of Paper's internal queues.
3. **Vantage core hook**: expose a plugin-facing "region task drain"
   point inside the island `par_iter` section of `World::tick`
   (`crates/pumpkin-core/src/world/mod.rs` ~line 2740). Plugins
   cannot reach this today — it needs a WIT/native API addition.
4. **Region partitioning**: fixed region grid per world + island→AABB
   computation (island member positions are available at partition
   time in `entity_islands::partition`).
5. **Confinement checks (optional)**: warn/reject world access from a
   thread whose region doesn't own the target — mirrors Folia's
   `IllegalStateException` behavior.
6. **Tests**: extend `FoliaSchedulerTests` with parallelism proof
   (two regions' tasks overlap in time) and ordering tests.

## Risks

- CraftBukkit shared state (world maps, entity lists, scheduler
  internals) is not thread-safe; confined access is required. Real
  Folia solves this with regionized internals — we approximate with
  island confinement + Paper's own Folia-aware code paths.
- Task timing: region tasks must fire once per tick in a stable
  order; drain must be deterministic per island.
- JNI attach/detach cost per rayon thread is paid once
  (`ensure_thread_attached` caches attachment).
