# 07 — Git Workflow

## Remotes

```bash
git remote -v
# origin   -> the Vantage fork (all pushes go here)
# upstream -> https://github.com/Pumpkin-MC/Pumpkin.git
```

`upstream` was added once with:
`git remote add upstream https://github.com/Pumpkin-MC/Pumpkin.git && git fetch --no-tags upstream master`

## Branches observed

- `master` — integration line; fast-forwarded only from reviewed candidates.
- `phase47-integration` — the big staged integration branch (150 staged paths
  at last check, patch SHA `a9d2f815...`).
- `feature/entity-ai-spawning`, `feature/inventory-integrity`,
  `feature/vanilla-gameplay-parity`, `feature/folia-native-regions` —
  per-workstream branches, pushed with `git push -u origin <branch>` and
  verified via `git rev-parse HEAD` + `git ls-remote origin refs/heads/...`.

## Rules actually followed

1. **Check upstream before every phase** and again "immediately before
   integration": `git fetch upstream master`,
   `git rev-list --left-right --count master...upstream/master`,
   `git log --oneline HEAD..upstream/master`.
2. **Preview merges safely**: `git merge-tree --write-tree master
   upstream/master | grep CONFLICT` before attempting a real merge.
3. **Merge upstream deliberately**: `git merge --no-edit upstream/master`,
   keep the diff (`git diff --binary --output=...patch`), review conflict
   resolutions separately from unrelated fixes.
4. **Worktrees for parallelism**: `git worktree list` is checked; separate
   worktrees per agent; `git worktree remove` after merge. The live worktree
   is never the experiment.
5. **Commit only verified work.** Agents never commit; the coordinator
   commits after independent review + retest. User instruction repeated:
   "commit and push to vantage" / "push first, then continue" — pushes happen
   at phase boundaries, often *before* starting the next phase.
6. **No force-push.** Upstream plan: "Fast-forward master only from a
   reviewed candidate containing both tips, with no unresolved release
   blockers. Do not force-push. Verify the remote SHA and counts. Retain the
   previous master SHA for a revert."
7. **Keep fork history and upstream history**: "Preserve both histories and
   all fork-specific work. The target is zero missing upstream commits. A
   positive ahead count is expected."
8. **Snapshot dirty state before risky ops**: outstanding changes including
   *untracked* tests are snapshotted separately; `git status --ignored
   --short` is used to see ignored artifacts; `git stash`-free approach —
   patches are exported (`git diff --binary --output=`) instead.

## Cross-machine sync

The repo lives on the Ubuntu host; the Windows side holds reports/patches.
Patches travel via `outputs/*.patch` and SSH. When the workspace moved from
Windows (`D:/test/Vantage`) to Ubuntu (`~/Vantage`), the coordinator fetched
the exact commit across machines (`git fetch --depth=1 D:/test/Vantage
1b8999fe...`) and deleted Windows caches to save disk.
