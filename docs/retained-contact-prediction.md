# Archived retained-body contact experiment

The runtime experiment from commit `866ab15` has been **removed**, including
its `experimental_contacts` configuration option and multiplayer plumbing.
It did not demonstrate a fix for a play-tested problem, and delayed rebound
remained in the simulations. The measurements below are historical findings,
not justification for restoring that contact model.

## What was observed

Java advances temporary, deforming contact probes and later reconstructs a rigid
car. The [rotation-transfer audit](pair-rotation-transfer.md) shows that a
probe's relative travel can be much greater than the retained corner's travel;
a missing finite-angle cross term does not explain that difference.

In the saved 120 Hz, combined-angle large fall, corner 0's temporary probe
reached the floor contact band at 1125 ms and its channel reflected upward.
The rebuilt rigid corner ended roughly 40 cm above the floor.

Calling this an erroneous “airborne impulse” was premature. The solver's
collision representation is the deforming probe, not the rebuilt rigid anchor.
Their disagreement is an observation of this architecture, **not independent
proof of a Java defect or a faulty timestep extension**. It has not been shown
to cause the player's reported ghost bounce.

## What was tried

The removed experiment predicted temporary rigid anchors from the existing free
turn and reconstruction, used those anchors for terrain contact, and transferred
the contact correction back into the original virtual compression calculation.
It introduced no persistent probes, new velocity channels, timers or fitted
bounce coefficients. It also required approaching rigid movement for horizontal
impulses.

With no contact, its free flight matched the existing solver exactly across
tilts, origin policies and trick inputs. From the identical saved pre-impact
state, it prevented the corner-0 reflection because its predicted rigid anchor
was clear of the floor. Those properties establish what the alternative model
did; they do not establish that the alternative model was desirable.

## Historical results

These are three-second flat-floor, full-model Tornado Shark observations with
both existing physics flags enabled, not parity tolerances or acceptance targets.

| 120 Hz scenario | Model | First contact | First upward centroid step | First corner-0 reflection |
| --- | --- | ---: | ---: | ---: |
| Steep, low drop | Existing | 8 ms | 100 ms | 92 ms |
| Steep, low drop | Removed experiment | 8 ms | 108 ms | 100 ms |
| Combined angles, 75 cm clearance | Existing | 25 ms | 217 ms | 433 ms |
| Combined angles, 75 cm clearance | Removed experiment | 33 ms | 100 ms | 258 ms |
| Combined angles, 20 m clearance | Existing | 575 ms | 692 ms | 1125 ms |
| Combined angles, 20 m clearance | Removed experiment | 583 ms | 783 ms | 1133 ms |

The large fall still had a late reflection. In the alternative model, the corner
ended about 8 cm above the plane after the response, versus about 40 cm in the
existing model. Post-response clearance must not be confused with the geometry
tested for collision. The combined 21 Hz case also changed substantially: its
first upward centroid step was 333 ms rather than 190 ms. There was no play-test
confirmation that the experiment improved either case.

## Retained diagnostics

`late_virtual_probe_reflection_and_retained_corner_clearance_are_distinct`
reproduces the original 120 Hz observation. It asserts the distinction, not that
contact must use rigid anchors or that the source behavior needs replacement.
The existing Java fixtures, authored-rate controls, saved-state handoffs and
modal rotation-transfer tests remain intact.

The current solver report includes `collision_probe0_cm`, explicitly separating
contact-pass geometry from the initial, free and rebuilt probes:

```sh
cargo test -p nfm-sim --lib late_virtual_probe_reflection
cargo test -p nfm-sim --lib report_landing_solver_layers -- --ignored
cargo test -p nfm-game report_landing_display_layers -- --ignored
```

Reports now run only the existing solver. Join solver/display rows only by
matching completed snapshot digest, as in [display layers](landing-display-layers.md).
The removed implementation and its reports remain recoverable from Git history;
no runtime compatibility option is retained.

The next investigation should explain the original contact/reconstruction
sequence against Java and authored-rate controls, and establish a connection to
the play-tested delay before proposing another behavior change.
