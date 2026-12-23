# Folia-native plugin scheduling

The goal is to support Folia-declared plugins while preserving region
confinement and the existing Java compatibility path.

## Current state

- PatchBukkit runs headless Paper 26.4.1 (build 81, alpha) in an embedded JVM. Java 25 or newer is
  required.
- `require-folia-support = true` skips jars that do not declare
  `folia-supported: true` in `plugin.yml` or `paper-plugin.yml`. The
  declaration alone does not establish API or threading compatibility.
- The Folia scheduler conformance tests cover async, global, region and entity
  scheduling in compatibility mode. Region and entity tasks currently run
  through the serialized JVM worker path.
- Entity events can be dispatched in place from existing entity island ticks.
  Those islands group interacting entities and do not establish ownership of
  every chunk within their bounds.

## Opt-in Java region callbacks

Set the JVM property `-Dpatchbukkit.folia-native-region-tasks=true` to route
Folia-declared region callbacks through PatchBukkit, the WIT scheduler and
the server tick barrier. The default remains Paper compatibility mode.
Match the runtime Paper version to the Java development bundle. Existing
configuration files with explicit version pins require separate review.
The Java tests exercise Bukkit entry points with a test transport. They
do not prove end-to-end execution across the JVM and native host.

## Region task queue

The PatchBukkit queue has moved to `pumpkin-scheduler` as
`RegionTaskRegistry`. It stores opaque payloads against an exact world and
chunk coordinate. World and region identifiers use `WorldDomainId` and
`RegionDomainId`.

Before any drain, the caller must publish the complete ownership claims for
one server tick with `begin_tick`. Each exact target is released only to its
unique claimed region in that world. Duplicate claims by the same region are
harmless. Conflicting claims and missing claims leave tasks pending. A later
tick may assign the chunk to another region. Island AABBs and fixed 8×8
coordinate buckets cannot establish ownership.

Drains require the matching tick and occur at most once per world and region
per tick. Repeated or stale tick publications are rejected. Tasks are ordered
by due tick and enqueue order, including requeued repeats. Cancellation removes
the pending occurrence; a task already returned to a caller cannot be
retracted. A repeat is requeued one period after its release tick. A zero
period or a period that overflows the tick counter produces no further
occurrence.

## Execution boundary

The server publishes claims for due tasks on loaded chunks only. It checks
chunk identity and holds a pin during dispatch. The serial owner dispatches
before world and island workers start. Busy guest roots defer without
blocking the tick. A plugin must not wait for work requiring that tick.
World unload pauses admission before saving. The server checks cancellation
again when a released batch reaches the handler.

Parallel writes remain disabled. Enabling them requires a separate audit of
world state, API thread checks and access across regions. Entity islands alone
cannot establish ownership of every chunk within their bounds.

## Entity lifecycle and plugin APIs

Rust Core exposes `schedule_entity` on the region task service. It tracks
weak instance identity, checks current world membership, and hands off tasks
during non-player dimension transfers. Reusing a numeric ID or UUID alone
cannot bind a replacement. Handlers can receive a retirement notification.
Java EntityScheduler still uses Paper. The current WIT API targets chunks,
and does not expose entity migration to guests.

See [Region task API](../crates/pumpkin-plugin-wit/REGION-TASKS.md) for the
WIT contract. Legacy Rust ABI plugins must be rebuilt against API 19.

## Measuring the queue

Run `cargo test --release --locked -p pumpkin-scheduler --test region_tasks_bench -- --ignored --nocapture --test-threads=1`.
The benchmark measures registry operations, including worker startup in
contended cases. It excludes world ticking, JVM transport, guest callbacks
and chunk loading. Use a separate live-server benchmark for tick budgets.
