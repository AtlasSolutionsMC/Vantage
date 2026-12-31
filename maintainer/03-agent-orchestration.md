# 03 — Agent Orchestration

## Roles

- **Root/coordinator** (`/root`): talks to the user, plans phases, reviews
  agent output, merges verified work, owns git and upstream decisions.
- **Worker agents**: spawned per bounded task. Observed `task_name` slugs:
  `containers`, `raids`, `blocks`, `clicks`, plus unnamed verify agents like
  `/root/verify476` ("Mencius").
- **Verification agents**: dedicated long-running agents that independently
  re-run the whole matrix and produce `REPORT.md` + evidence bundles.

## Spawn parameters (observed verbatim)

```json
{
  "task_name": "containers",
  "model": "gpt-6-luna",
  "reasoning_effort": "high",
  "fork_turns": "none",
  "message": "<encrypted brief>"
}
```

- `reasoning_effort: "high"` for real implementation/verification work;
  `"low"` was used for a trivial probe (`clicks`).
- `fork_turns: "none"` — agents start clean, briefed by message, not by
  inheriting the whole conversation.
- The user repeatedly prescribed: "GPT-6 Luna High, one agent at a time, like
  before" and once "run 3 in parallel, then analyze results like before".

## Briefing style

Agent briefs are self-contained (agents cannot ask the user questions). They
include: the exact files/scope, the reference behavior to compare against
(Vanilla class names, Paper patch names), the required tests, and the report
format. The coordinator's own instructions to agents mirror the phase doc.

## Supervision loop (observed counts over ~4 days)

| Tool | Count | Purpose |
|---|---:|---|
| `spawn_agent` | 26 | start a bounded task |
| `followup_task` | 35 | send additional work to an existing agent |
| `send_message` | 28 | steer/clarify a running agent |
| `wait` | 168 | block until agent(s) report (often with timeout → "Wait timed out.") |
| `interrupt_agent` | 6 | stop an agent gone off-track |
| `list_agents` | 2 | inventory check |

- The coordinator does **not** watch agents in realtime. It waits, then
  reviews the final report and the actual diff itself ("you don't need to
  read it realtime — I'll check maintenance when it's done, and you check the
  code and review another round before continuing").
- `wait` timing out is normal; the coordinator re-waits or checks progress.
- When the user says an agent is unnecessary ("do each agents but not
  testing style", "you don't need to do anything, let agents find the info
  themselves"), the coordinator adjusts delegation depth accordingly.

## Parallel work pattern

For the "3 4 5 in parallel, review together, then 6 alone" plan, each agent
worked in its **own worktree** (`~/phase47/3`, `~/phase47/4`, `~/phase47/5`)
and produced `.patch` files (`3.patch`, `4.patch`, ...) plus logs. A
`combined` worktree then merged the accepted patches for joint verification.
Conflict-prone or dependent items are never parallelized — item 6 ran alone.

## Agent final-report format (observed, repeated across ~40 reports)

```
Phase X.Y complete. <one-line outcome>

- <what changed, with file/class names>
- Compared Vanilla `<ClassA>`, `<ClassB>` ... with Paper's <area> patches.
- Tests passed: `<filter>` N/N. `git diff --check` passed.
- <explicit limitations / unimplemented Paper-only features>
- No commits made. / No commits or live tests.
```

Verification agents additionally return:

```
Message Type: FINAL_ANSWER
Task name: /root
Sender: /root/verify476
Payload:
<decision: PASS / BLOCKED + reasons>
[Report](.../REPORT.md) · [Evidence](...-evidence.zip)
No product source or live services were modified.
```

## Review duty is non-delegable

The coordinator independently: reads the diff, re-runs the focused tests,
checks `git diff --check`, compares clippy/fmt scope, and only then decides
commit/push. User instruction, repeated verbatim across phases: "you review,
then test again, then continue."
