# Physics test contracts and outstanding failures

Java parity, a justified time conversion, gameplay quality and rollback
determinism are different contracts. They must not be judged using one failure
count. In particular, deterministic replay means repeating the same simulation
at the same tick rate; it does not mean identical trajectories at different
rates.

## Source parity

The four integration tests in `tests/physics.rs` (enabled by `legacy-oracle`)
compare the ordinary source step with independently executed Java fixtures.
They currently pass. Their coverage is finite, not proof of exhaustive parity.
The authored duration is one update at `1100/53` Hz. A configured 20 or 21 Hz
step deliberately has a slightly different duration. Experimental motion also
contains documented geometric corrections, continuous arithmetic and behavior
choices, so bitwise Java equality is not its contract even at native duration.

For an unexplained difference near that rate, compare the same state at source
duration before investigating subdivision. The [re-entry direction fix](contact-reentry.md)
is an example: it corrects a mistaken experimental policy visible at native
duration, rather than tuning high-rate bounce strength.

## The original eight unit failures have been reviewed

The [component review](failure-component-review.md) records the reproducing
states, corrected contracts, actual AI defect, unchanged gameplay requirements,
and remaining content-level failures. The simulation unit suite now passes all
322 checks with `legacy-oracle`; 63 observation reports remain ignored.

The result came from separating quantities and responsibilities, not fitting
physics to endpoints: target validity versus pursuit admission, driving setting
versus passive velocity, actual contact probes versus rigid reconstruction,
and individual reflections versus complete-bounce timing. Finite-platform
projection is also checked against independently executed Java, including the
subsequent rigid-corner residual. Java-reference and
same-rate replay checks remain strict. The later
[source contact-direction repair](contact-reentry.md#source-direction-bug-and-independent-flag-v75)
has a Java reproducer, a frozen same-state comparison, and a full neutral-landing
motion regression. Its clock and Java bug-fix switches remain independent. The
[source origin-drift follow-up](contact-reconstruction.md#missing-ground-contact-source-origin-drift-v76)
adds strict Java phases, a derived coordinate-error contract, and predicted
contact ticks for each declared gravity integrator. It removes the incomplete
drops without changing observation windows or fitting gravity.

## Continuing workflow

- Keep Java fixtures as source-port checks.
- Freeze the incoming state at the first failing boundary; do not require a long
  flight to reproduce a small local operation.
- Check the input quantities and units before changing runtime code.
- Distinguish established time conversion, experimental adaptation and reproduced
  Java bugs. Ordinary Rust AI logic is outside those physics options.
- Keep scenario coverage after reducing the local contract. Invalid expectations
  should be replaced with justified checks, not met using a new coefficient.
- Keep motion alarms running even when an earlier penetration observation fails.
- Treat the remaining content sweeps as unqualified; green unit tests alone do
  not establish complete Java handling or correct behavior on every track.
