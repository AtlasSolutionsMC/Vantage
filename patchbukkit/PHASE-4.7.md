# Phase 4.7 | Chunk delivery, plugin compatibility and Pumpkin integration

Status: planned. No scenario below is marked as passed. Mob spawning, structure rules and spawners remain a separate gameplay backlog item.

## 4.7.1  Preserve a reproducible baseline

Record the feature branch at 82562edfd and snapshot the outstanding 4.6 changes separately, including untracked tests. Keep the live instance and its world untouched. Use isolated worktrees, loopback ports, separate build directories and disposable copies of the same world. Record Git SHA, patch hash, Rust and Java versions, configuration, seed and SHA-256 of the executable, native library, embedded JAR, Paper bundle and plugins for each run. Never mix build outputs.

Start with Vantage master 8e1292782. Keep the incident artifacts as a separate comparison if available. A rebuilt baseline cannot establish the exact behavior of the deleted executable. Run one change at a time. Review and rerun each change before proceeding.

## 4.7.2  Reproduce missing terrain (P0)

Use an automated native Java 26.4.1 protocol client directly against Vantage. Run the matrix below before changing forwarding. Test a fresh world and a saved world. Join, cross the view boundary, teleport from spawn to the origin, change dimension, reconnect and restart. Compare client-decoded block samples and collision against server state. Use Vanilla Java and matching Paper as behavioral references.

Trace batch ID, chunk coordinates, interception result, writer completion, outbound order and client ACK. Capture no authentication data. Distinguish generation, queueing, socket writes and successful client decoding. Track tick lag separately.

The leading hypothesis is that Java assumes delivery while the Rust writer reports cancellation. Inspect handler.rs, net/java/outgoing.rs and JavaClient::send_chunks. Add a failing regression test before changing the implementation. If it does not reproduce, inspect pipeline activation, codec errors and ACK progress before selecting a fix.

## 4.7.3  Verify delivery and failure handling (P0)

Exercise direct writes, Java forwarding, intentional cancellation, failed forwarding, disconnect and backpressure. Preserve ordering and propagate the actual writer outcome. Enqueue alone cannot prove delivery. Assert one start, each intended chunk once, one finish with the actual count and a matching ACK for successful batches. Verify bounded recovery on failure, no orphan batch and no hung completion. Run the regression against both the failing and fixed revisions.

## 4.7.4  Test plugins and scheduling

| Configuration | Required evidence |
| --- | --- |
| Rust server without PatchBukkit | Native terrain and collision baseline |
| PatchBukkit alone, then test plugin | Login, command, event cancellation, disable and reconnect |
| ViaVersion alone, then with ViaBackwards | Native path first, then 1.21.11 translation where supported |
| ViaProxy as a separate route | Compare against direct login and locate translation failures |
| Folia compatibility mode and opt-in native callbacks | Check declared plugin admission, rejection of undeclared fixtures under strict policy, ordering, cancellation and unload |
| Rust API 19 and WASM fixtures | Load, schedule, cancel, unload and verify no callback after teardown |

Record plugin versions and admission decisions. Treat a rejected plugin as an admission result, never as a successful packet test. Keep production policy unchanged. Recheck ProtocolPluginsLoadTest and VirtualChannelPipelineTest initialization failures. Reproduce the async Chunk getEntities warning on rejoin. Verify actual JVM-to-host callbacks beyond the test transport. Run the outstanding entity migration tests, including retirement and ID reuse. Keep parallel writes disabled.

## 4.7.5  Integrate Pumpkin independently

Refresh remote refs and record the exact range at execution. At planning time origin/master was 8e1292782 and Pumpkin master was 0f2b4d0c0, four incoming commits. Compare the accepted baseline, the isolated upstream merge, and the combined candidate with reviewed 4.6 and bug fixes. Keep conflict resolutions separate from unrelated fixes.

| Incoming change | Regression checks |
| --- | --- |
| 2a216cfa1 fishing | Cast, reel, logout and duplicate drops |
| 64853977a beacon | Activation, obstruction and effect removal |
| c0763a5a3 redstone | Scheduled tick order, observer pulse, pistons, fluids and cancellable physics |
| 0f2b4d0c0 conduit | Waterlogging, deferred scan and chunk reload |

Recheck observer.rs, player.rs, plugin/mod.rs, world/mod.rs, neighbor_updater.rs and level.rs. Map the deleted neighbor updater behavior to its replacement before resolving the deletion. Check chunk pins and unload, plugin hooks, inventory on death, recipe unlocks and ghost recipes. Rerun the packet and plugin matrix after integration.

## 4.7.6  Release decision

Run formatting, Clippy, affected Rust tests and dependents, Java Gradle tests and release builds. Separate compilation from server measurement. Repeat each matched workload three times with identical settings. Record p50/p95/p99 tick time, time to first decoded terrain, chunks per second, CPU, peak RSS and retained tasks after unload. Report raw results and baseline deltas. Investigate repeatable regressions before approval.

Block release for missing terrain, duplicate or lost items, unresolved thread violations, missing required tests or unverified forwarding. Record each failure with revision, scenario, expected and observed results, trace and retest. Archive the last verified binary and matching plugins, configuration and pre-upgrade world snapshot. Rehearse rollback on copies. Require independent review and a fresh test run before merge or deployment.
