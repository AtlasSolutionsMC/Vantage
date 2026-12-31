# Folia-native plugin scheduling

Rust owns world state and task dispatch. The embedded JVM loads admitted
Java plugins and retains their callbacks; it is not a second authoritative
Minecraft world. The current Paper development bundle is
`26.4.1.build.81-alpha`, with Java 25 required.

## Admission is mandatory

Every Java plugin, including dependencies and test plugins, must declare
the top-level YAML boolean `folia-supported: true` in the descriptor used
by Paper. Invalid or conflicting descriptors are rejected before plugin
initialization. A string such as `"true"` does not satisfy the policy.

The old `require-folia-support = false` setting is ignored with a warning.
Neither the compatibility path nor the native path may bypass admission.
Declaring Folia support is a load prerequisite, not proof that a plugin's
APIs or threading assumptions are supported.

## Opt-in native dispatch

Native scheduling is experimental and disabled by default. The JVM system
property `patchbukkit.folia-native-region-tasks=true` selects the native
bridge at startup. Removing that property restores compatibility scheduling
without relaxing Folia-only admission.

```
Java Folia scheduler API
  -> FoliaTasks / FoliaSchedulers
  -> scheduler.proto and JNI
  -> pumpkin:plugin@0.2.1 scheduler imports
  -> Rust task owner and current region route
  -> JVM callback
  -> completion, cancellation or terminal retirement
```

The bridge carries task and plugin-generation identifiers. Java retains
callback references until their lifecycle ends. Dispatch must not hold a
callback-table lock while executing plugin code.

## Ownership and execution boundaries

Ownership checks use Vantage Core's active invocation, world identity and
current region route. A fixed chunk grid or an entity's old position is not
authorization to mutate world state. Entity tasks identify a live entity
with its UUID and runtime ID and must follow ownership changes or retire.

The v0.2 scheduler interface exposes `schedule-owned-task`,
`cancel-owned-task`, `owns-chunks` and `owns-entity`. The frozen v0.1
interface is unchanged. Inclusive chunk-rectangle queries must cover every
chunk, not only their corners.

- Global callbacks follow the Rust global tick. Global ownership does not
  grant permission to write arbitrary regions.
- Region callbacks resolve their target through Core. Read-only parallel
  dispatch is distinct from permission to write in parallel.
- Entity callbacks must not outlive their target or run again for a reused
  entity identity.
- Async callbacks use real time, not tick time, and have no region-write
  authority merely because they came from a scheduler.

The existing plugin tick barriers remain in place while these paths are
being validated. Do not weaken them to make a concurrency test pass.
Paper/CraftBukkit internals are not automatically region-safe because a
plugin declares Folia support.

## Verification and release gate

Record three independent results for each plugin and API:

1. The original plugin JAR passed admission.
2. The particular method and overload passed a behavioral test.
3. A Java-to-Rust-to-Java trace proved native dispatch for that test.

Tests must cover task state, callback exceptions, cancel-during-run,
plugin disable/re-enable, retirement, world unload and shutdown. Compare
scheduler contracts with a versioned Folia reference; record version gaps
instead of treating a different protocol version as equivalent.

Before enabling parallel writes or changing defaults, verify independent
regions can overlap while the same owner cannot write concurrently. Run
join/rejoin, teleport, chunk delivery and inventory checks with a client.
Measure matching baseline and native workloads at least three times,
including tick/callback latency percentiles, JNI traffic, CPU, memory, GC
and references or tasks retained after unload.

Keep native scheduling opt-in if there is an ownership violation,
deadlock, duplicate or missing callback, item duplication, missing chunk,
or admission bypass. A passing build or a plugin reaching `onEnable` is
not a release decision.
