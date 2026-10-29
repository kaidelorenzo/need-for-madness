# Ramp entry and stale flat-ground contacts

This investigation follows the [near-rest correction](contact-response-boundaries.md).
The existing standard/table-ramp flip sweep already passed in the experimental
path before this change. The corresponding ordinary-path sweep still fails at
higher rates. Those failures do not establish a current default-mode flip.

## The first unjustified change in the entry trace

Use Tornado Shark, full power, full throttle, initial speed 282, starting at
`(0, 250-grat, 5000)` toward isolated `ramp30.rad` at `(0,250,9000)`, heading 0.
The source ordering is floor projection, tracker/ramp projection, compression
alignment, flat-ground angle snap, then body reconstruction.

At first contact, the floor pass counts four corners. The ramp pass then raises
the front pair off that floor and computes a useful upward pitch. The later
snap still uses the earlier four-corner count and can erase that turn:

| Path | First-contact tick | Pitch selected by alignment | After the old snap | After this change |
| --- | ---: | ---: | ---: | ---: |
| Original source clock | 12 | 18° | 18° | unchanged |
| Experimental 21 Hz | 12 | 8.053° | 0° | 8.053° |
| Experimental 120 Hz | 69 | 5.109° | 0° | 5.109° |

At 120 Hz the projected front pair is 8.31 cm above the rear pair. Despite that,
the old reconstruction kept the car level and lifted its rear axle off its
projected ground support. The actual-simulation regression reproduces the same
problem at 21 Hz: a 3.54 cm support-height difference produced zero chassis pitch.
This is a discarded contact response, not simply a different jump distance.

Java's snap zeros angles within ten degrees when its count indicates four floor
contacts. A coarse entry often generates more than ten degrees and escapes the
snap. Smaller increments and different first-contact sampling more often enter
that snap window. The port followed the source code; the invalid assumption is
that the floor count still describes the contacts after later ramp projections.

## Change and boundaries

The experimental solver now tracks the last horizontal projection per corner:

- Floor projection records height 250; raised-flat projection records its height.
- An actual inclined-plane projection invalidates that corner's flat-plane tag.
- Flat snapping additionally requires four surviving tags at the same height.

Equal authored heights identify one plane across object seams. This uses integer
contact provenance, avoiding a fitted distance tolerance or comparisons between
reconstructed floating-point heights. The tags are local scratch state rebuilt
each tick, not new rollback state. A full-support latch obtained specifically
from flat snapping is consequently no longer granted by the stale floor count.
Other source support and recovery rules retain their order and timing.

The ten-degree snap thresholds, slope depth/divisor response, restitution,
compression clock and weak angular law are unchanged. No velocity gain, angular
cap, grace interval or timestep multiplier was added. The ordinary comparison
path keeps the original count-based rule exactly. The existing
`experimental_scaling` flag selects the adaptation.

This is an eligibility correction for a pose operation, not a simultaneous
contact solver. Rigid reconstruction can still leave probe/body penetration.
The remaining takeoff-speed and bounce discrepancies require separate tracing;
this change does not qualify the complete ramp velocity law.

## Independent reference and verification

`nfm-tools/oracle/RampStepRunner.java` executes the extracted pinned Java drive
and stunt code with parsed Tornado geometry and the four authored ramp30 tracker
boxes. Rendering is stubbed. An observation-only subclass is checked against the
uninstrumented drive on every step. The checked-in `ramp_steps.csv` covers 36
source updates: 252 phase samples plus a header. Rust's ordinary source path
matches those samples. This is numerical component qualification, not a complete
graphical Java race comparison.

The new actual-simulation regression checks headings 0°/90° at 21/120/240 Hz,
covering both slope branches, and exact GGRS replay from the saved entry state.
Both existing experimental standard/table-ramp and near-rest recovery checks
continue to pass. Full simulation units report **237 passed, the same 13 existing
failures, 55 ignored**. Java fixture regeneration, four Java-reference integration
checks, seven replay tests, multiplayer agreement and protocol checks pass.
Strict Clippy passes for the affected crates.

The 20,208-row matrix leaves Java and ordinary rows identical. Of 9,024
experimental rows, 363 change; there are zero motion alarms or nonfinite states.
The count above 0.1 cm penetration remains 7,507. These observations are not
acceptance budgets. The active neutral-slanted rebound-completion failure and
six landing-sweep failures remain enabled and unresolved.

```sh
cargo test -p nfm-sim --lib mixed_floor_and_ramp_contact
cargo test -p nfm-sim --lib authored_ramp_phases_match
cargo test -p nfm-sim --lib report_ramp_contact_phases -- --ignored --nocapture
cargo run -p nfm-tools -- oracle
```

The report writes `nfm-ramp-phases.csv`, `nfm-ramp-slopes.csv` and
`nfm-ramp-angles.csv` under the system temporary directory. Slope records contain
depth, divisor and vertical rates before/after each response; phase and alignment
records distinguish geometric corrections, angular response, snapping and final
body reconstruction. Content fingerprint v59 / protocol 106 require matching
multiplayer builds.

The [takeoff follow-up](ramp-takeoff-trace.md) adds independent dirt-ramp coverage,
speed-reset observations and equal-time velocity budgets. It identifies a
compression-angle blind spot and a separate contact-feedback gap without changing
the runtime response.
