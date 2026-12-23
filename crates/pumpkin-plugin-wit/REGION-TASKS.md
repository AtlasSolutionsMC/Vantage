# Region tasks

The v0.2 scheduler accepts an exact world and chunk target.

```wit
schedule-region-task: func(handler-id: u32, world-name: string, chunk-x: s32, chunk-z: s32, delay-ticks: u64, period-ticks: option<u64>) -> option<u64>;
cancel-region-task: func(task-id: u64) -> bool;
```

The world name follows `get-world-by-name`. Scheduling resolves the loaded
world immediately and binds the task to that world instance. Unknown worlds,
zero periods, tick overflow, and exhausted IDs return none. A missing period
runs once. A delay of zero runs no earlier than the next tick.

The host invokes the existing `handle-task` export with the handler ID and
server resource. It waits for the callback to return before releasing the
chunk pin or continuing world ticks. Callbacks must return without waiting for
work that requires the current tick to finish. The Rust SDK's
`scheduler::schedule_region_task` accepts a synchronous closure. The ordinary
task scheduler retains its existing asynchronous behavior.

The server does not load missing chunks for these tasks. A due task waits until
its target chunk is loaded and can be pinned. Wasm and native WIT tasks also
wait for an available guest admission without blocking the tick. Repeats are due one period after
the tick on which the previous occurrence was released. World unload cancels
its tasks. Plugin unload cancels all tasks owned by that plugin. Cancellation
returns false for unknown, completed, or other plugins' task IDs.

The Rust SDK retains a repeating closure until it is cancelled. After a world
unloads, call `cancel_region_task` with its ID to release that closure even if
the host reports the task was already cancelled.
