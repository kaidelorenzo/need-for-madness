# Wall entry repair (physics v82)

Two reported pass-throughs reproduce in the experimental path with Tornado
Shark: steering into a wall while driving along it, and approaching the sides
of the original `offramp`/`sofframp` dirt models. The repairs change wall contact
eligibility, not restitution, steering, slope strength or time scaling.

## Rotation was omitted from the entry test

`WallStep` distinguishes front-side entry from an arrival behind a one-sided
wall. It previously saved the temporary probes **after this update's steering
and airborne rotation**. A corner could therefore rotate across a wall and
already appear behind it in the supposed previous position. Its contact was
rejected and the car could keep driving through.

Front-sidedness now uses the physical shape at the start of the update, before
those rotations. Temporary movement probes and the source collision order are
otherwise retained. This adds no persistent wheel/contact geometry.

The negative-control regression fails without the repair: the first rotated
corner crosses the wall at 20 Hz. In the longer 120 Hz reproduction, the car's
center travels more than three metres behind the plane in about a second.
With the repair, steering/neutral input cases keep their physical wheel anchors
outside while continuing to move along the wall. The small clearance tolerance
is for floating-point reconstruction, not a new collision margin.

## A slope could hide the later wall face

The original dirt ramps contain both sloped trackers and solid cardinal side
faces. The ordered contact pass marks a wheel handled after a slope. The
experimental wall solver inherited that filter, so a slope could suppress the
later wall's front-side entry. On the next tick, the wheel was already inside
and failed the wall solver's one-sided-entry check.

Solid cardinal faces now remain eligible after an earlier tracker handles the
wheel. They still must satisfy the authored finite bounds and the wall solver's
front-side test. The existing impact response supplies the outward velocity.

Without this second repair, the real `offramp` regression records a wheel about
84 cm behind its side face at 20 Hz, while still inside the face's height/span.
Both original dirt-ramp models also reproduce full crossing at 120 Hz. With the
repair they remain outside the finite side faces and produce an outward rebound.
Passing over the face or beyond its end remains legal.

These repaired our wall adaptation, not newly discovered Java defects.
In v82 they belonged to `experimental_scaling`. As of v83, the entire intentional
wall behavior change is owned by `java_bug_fixes`; see the [option audit](physics-options.md).
With that flag disabled, either scaling setting retains the original wall rules.
Java's original wall branch does not have our strict previous-front-side gate,
so combining its handled-wheel filter with that gate needed additional care.
The physics agreement fingerprint advances to v82; the wire format is unchanged.

## Checks

```sh
cargo test -p nfm-sim --lib experimental_steering_along_a_wall_cannot_rotate_the_car_through_it
cargo test -p nfm-sim --lib experimental_slope_contacts_do_not_hide_solid_dirt_ramp_sides
cargo test -p nfm-sim --lib wall_contact_tests
```

The two new regressions cover 20, 21, 60, 120 and 240 Hz, both sides of each
wall axis, steering in both directions, and both real dirt-ramp models. Existing
back-side entry, finite-end exits, translated/rotating clearance, perpendicular
walls, impact/drive-pressure separation and rollback checks remain relevant.
The optional `report_dirt_ramp_side_entry` report writes bounded trajectory CSVs
in the temporary directory and compares the Rust source-step control separately.
It does not treat ending on the opposite side as a failure by itself: going
above a finite wall is legal; the regression checks overlap inside its envelope.
