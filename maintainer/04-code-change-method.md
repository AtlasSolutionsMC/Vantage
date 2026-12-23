# 04 — Code Change Method

## Before touching code

1. **Check upstream first.** Fetch `upstream/master`, record SHAs and the
   incoming range. Integration work keeps "conflict resolutions separate from
   unrelated fixes."
2. **Map deletions before resolving them.** "Map the deleted neighbor updater
   behavior to its replacement before resolving the deletion" — upstream
   refactors are understood, not blindly accepted.
3. **Read the references.** Vanilla behavior is established from decompiled
   Java (dumps stored in `work/*.txt`) and Paper's patch set. Agents name the
   exact classes they compared.
4. **Write the failing test first** for bug fixes ("Add a failing regression
   test before changing the implementation").

## While changing

- **Small, scoped diffs.** Reports enumerate exact files and behaviors; a
  phase touches dozens of files but each change is individually justified.
- **Preserve unrelated state.** "The 150 pre-existing staged paths were
  preserved. The 16 changed paths remain unstaged." Agents never sweep
  unrelated dirty files into their change.
- **Don't change production policy to make a test pass.** "Keep production
  policy unchanged." "Keep parallel writes disabled" until explicitly enabled.
- **No API/ABI churn without need.** One agent "removed the `ScreenHandlerFactory`
  ABI change" after review — compatibility surface is protected.
- **Match reference semantics exactly**, including odd ones: "Default dust
  update ordering to match Java `HashSet<BlockPos>` iteration", "Corrected TNT
  priming timing, cancellation, gamerules, explosion yield, fire, and
  replacement preservation against Vanilla/Paper behavior."

## Testing discipline inside a change

- Focused `cargo test --locked -p <crate> --lib <filter>` runs per change.
- `git diff --check` before reporting.
- rustfmt on touched files; clippy scoped with `--no-deps`.
- New regression tests are named after the bug (`forwarded_current_version_packet_is_written_before_completion`).
- When a test itself is wrong, fix the test and say so: "Corrected the heart
  test to drain the scheduled check before dispatch, which models the save
  race the test describes."

## What agents must NOT do

- No commits, no pushes (the coordinator owns git).
- No live-server testing, no touching the running instance or its world.
- No claiming unverified paths: transport tests are not "native integration";
  plugin boot is not "translation works"; a rejected plugin is an admission
  result, not a pass.
- No expanding scope: deferred items stay deferred and are named in the report.
