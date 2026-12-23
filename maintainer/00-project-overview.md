# 00 — Project Overview

## What Vantage is

Vantage is a downstream fork of **Pumpkin** (`github.com/Pumpkin-MC/Pumpkin`),
the open-source Minecraft server written in Rust. The fork adds:

- **Regionized multithreading** in the spirit of Folia/PatchBukkit: the world is
  split into regions that tick in parallel (`crates/pumpkin-scheduler/src/region_tasks.rs`,
  `crates/pumpkin-world/src/block_update/`, `crates/pumpkin-world/src/tick/scheduler.rs`).
- **PatchBukkit** (`patchbukkit/`): a Java bridge so Paper/Folia-style plugins
  run on the Rust server — `patchbukkit/rust` (native lib), `patchbukkit/java`
  (Gradle build, `RegionTaskBridge.java`, `HeadlessPaperServer.java`,
  `PluginCompatibilityFilter.java`, `VirtualChannelManager`).
- **WASM plugin runtime**: `crates/pumpkin-plugin-wit` (WIT API, currently
  v0.2), `crates/pumpkin-plugin-runtime`, `crates/pumpkin-wasm-host`.
- Vanilla/Paper **behavior parity** work: redstone (observer, comparator,
  repeater, wire), pistons, fluids, entity AI (brain/sensors/goals), villager
  POI/job sites, navigation, spawners, collisions, inventory integrity,
  chunk delivery over the Java protocol.

## Machines and remotes

| Role | Detail |
|---|---|
| Controller | Windows workstation (`C:\Users\AlphaComputer`). Chat workspace: `Documents\Codex\2026-12-20\new-chat` with `outputs/` (reports) and `work/` (scratch, benchmarks, decompiled references). |
| Build/test host | Ubuntu machine reachable via `ssh -o BatchMode=yes 192.168.1.106`, user `alphacomputer`. Main checkout `~/Vantage`; integration workspace `~/phase47/` (`combined`, numbered worktrees `3`, `4`, `5`, `verification/`); build cache `~/.cache/vantage/`. |
| Git `origin` | The Vantage fork remote (the user's own repository). All pushes go here. |
| Git `upstream` | `https://github.com/Pumpkin-MC/Pumpkin.git` — added with `git remote add upstream ... && git fetch upstream master`. Upstream is checked before every phase and merged deliberately. |

## Key directories on the Ubuntu host

```
~/Vantage                 # main working checkout (master + feature branches)
~/phase47/combined        # staged integration worktree (phase47-integration)
~/phase47/{3,4,5}         # per-agent parallel worktrees with .patch outputs
~/phase47/verification/   # verification agent workspace, REPORT-*.md
~/.cache/vantage/         # shared CARGO_TARGET_DIR / build logs / compile caches
~/phase47/env             # environment script sourced before builds/tests
```

## Session topology (observed)

- One **root thread** (the chat the user talks to, model `gpt-6.3-astra`).
- Sub-agents spawned via `spawn_agent` with `model: "gpt-6-luna"`,
  `reasoning_effort: "high"` (real work) or `"low"` (trivial probes),
  `fork_turns: "none"`, and a short slug `task_name` (`containers`, `raids`,
  `blocks`, `clicks`, ...). Agents get human nicknames (e.g. `Mencius`).
- Over ~4 days the root issued: **26 `spawn_agent`, 35 `followup_task`,
  28 `send_message`, 25 `wait`, 6 `interrupt_agent`, 2 `list_agents`**.
- Long-running checks are done by spawning a **verification agent** that works
  autonomously for many hours and returns a `FINAL_ANSWER` with a report path.
