# Vantage Maintainer Handbook

This folder documents the observed working behavior of the long-running Codex
session that maintains **Vantage** — a fork of [Pumpkin-MC/Pumpkin](https://github.com/Pumpkin-MC/Pumpkin)
(a Minecraft server written in Rust) extended with Folia-style regionized
multithreading, a PatchBukkit Java plugin bridge, and WASM plugin support.

It was written by analyzing the actual session logs, phase documents, agent
reports, and workspace artifacts produced between 2026-12-19 and 2026-12-23.
Every rule below is grounded in something the session actually did — not an
idealized process.

## Read in this order

| File | Covers |
|---|---|
| `00-project-overview.md` | What Vantage is, machines, remotes, directory layout |
| `01-core-principles.md` | The non-negotiable working agreements |
| `02-phase-management.md` | How phases are scoped, numbered, and documented |
| `03-agent-orchestration.md` | Spawning, briefing, supervising, and reviewing sub-agents |
| `04-code-change-method.md` | How code changes are researched, written, and scoped |
| `05-build-and-test.md` | Exact build, lint, and test commands and gates |
| `06-verification-and-release.md` | Independent verification, release decisions, benchmarks |
| `07-git-workflow.md` | Branches, upstream sync, commits, pushes |
| `08-infrastructure.md` | The Ubuntu build host, SSH, environments, caches |
| `09-reports-and-evidence.md` | Report formats, naming, evidence bundles |
| `10-pitfalls-and-lessons.md` | Failure modes already hit and how they were handled |

## The one-paragraph version

A coordinator agent (the "root" thread) talks to the user, writes phase plans,
and delegates bounded work to sub-agents (`gpt-6-luna`, reasoning effort
`high` for real work, `low` for trivial probes). Sub-agents work in isolated
worktrees on a remote Ubuntu build host, compare behavior against decompiled
Vanilla Java and Paper patches, prove changes with focused Rust/Java/WASM
tests, and report back in a strict format. The coordinator independently
reviews code, re-runs tests, merges verified patches, syncs upstream Pumpkin,
and only then commits and pushes. Nothing is claimed without evidence, and
every report states explicitly what was *not* verified.
