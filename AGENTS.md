# Project instructions

Use the existing checkout. Cloud tasks are already isolated; do not create Git
worktrees unless the user explicitly requests one.

Read README.md, docs/architecture.md, and docs/physics.md before changing the
simulation. The multiplayer Java reference is pinned and read-only under
reference/multiplayer-java. Follow the user's guidance reference at
https://gitlab.com/kaidelorenzo/guidance.

Keep the legacy physics logic as a direct behavioral port. Do not introduce a
replacement physics library, delta-time integration, or arithmetic refactors
without Java reference evidence. Keep rendering, UI, clocks, and UDP outside the
simulation schedule. New mutable physics fields must be included in snapshots
and in the canonical fingerprint. Process interactions in stable PlayerId order.

Run `just check` (or the equivalent commands in README.md). For physics changes,
also run `cargo run --locked -p nfm-tools -- oracle` and explain intentional
fixture changes. Do not claim cross-platform determinism from a single-host test.

In the managed cloud environment, source tools/cloud/env.sh before commands.
Use tools/cloud/smoke.sh for rendered validation; do not expose localhost previews.
