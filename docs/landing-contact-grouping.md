# Java landing contacts: angle, speed and update phase

The current landing investigation separates whole-car rebound from staggered
wheel impacts before introducing another configured-rate response. This is an
observation of the source engine, not a new collision model or a requirement
that high-rate trajectories match Java endpoints.

## Reproducible source test

```sh
cargo run -p nfm-tools -- oracle
cargo test -p nfm-sim --all-features first_impact_grouping
```

`LandingSweepRunner.java` calls the extracted, unchanged `Mad.drive` against
its base floor. The normal oracle verifies its checked-in
`landing_contact_sweep.csv` alongside all existing source fixtures. No damage,
response, contact or rotation method is replaced for this experiment. It uses
the same controlled Tornado wheel geometry as the existing driving oracle:
130 units across, 202 front-to-back, and ground offset 44.

There are 9,728 first impacts: 19 roll/pitch combinations, eight incoming speeds
and 64 deterministic initial gaps spanning approximately one update of travel.
All probes begin outside the source five-unit contact reach. Gravity is included:
the initial wheel velocities are `impact_speed - 7`, so each incoming velocity
at contact is exactly the reported speed. The original integral body origin and
source rotation operations are retained. Quantization can repeat nearby gaps;
these samples are a controlled phase sweep, not a statistical population.

The runner checks the number of reflected velocities against the source
geometric crossing condition, requires equal outgoing velocities for a whole-car
impact, and checks that its physical and visible orientations are unchanged.
The selected non-cardinal angles avoid the separate near-flat/full-support
snapping interval. The CSV records counts and maximum first-step rotations.
This tests first impact, not a whole landing trajectory or actual stage drops.
Other car geometries, slopes and incoming angular motion remain unqualified.
The Rust source-update regression independently repeats all 9,728 setups and
checks the Java counts, maximum rotations and equal whole-car rebound.

## Results

Speed below means downward source units per authored update, not throttle or
the scalar driving-speed field. One authored update is approximately 48 ms.

| Initial roll / pitch | Vertical probe spread | Whole-car impacts at speed 200 | At speed 400 |
| --- | ---: | ---: | ---: |
| 0 / 0 | 0.0 | 64/64 | 64/64 |
| 15 / 0 | 33.6 | 53/64 | 59/64 |
| 45 / 0 | 91.9 | 35/64 | 49/64 |
| 90 / 0 | 130.0 | 22/64 | 43/64 |
| 0 / 45 | 142.8 | 18/64 | 41/64 |
| 0 / 90 | 202.0 | 0/64 | 32/64 |
| 30 / 30 | 157.3 | 14/64 | 39/64 |
| 60 / 60 | 231.2 | 0/64 | 27/64 |

Every whole-car first impact in this sweep retained its physical and visible
orientation. At speed 600, side-on still produced only 50/64 whole-car impacts;
nose-down produced 42/64. There is no single finite speed above which every
sample groups all four contacts.

For an initially rigid car with equal incoming probe velocities, let `h` be the
vertical spread of the probes, `g` the lowest probe's distance above the contact
threshold at the start of the update, and `v` the downward travel that update.
All four cross together when `v > g + h`. Thus `v > h` is necessary but not
sufficient. A uniform phase sweep approaches a grouped fraction of
`max(0, 1 - h/v)`, with source integer/trig rounding. The observed table agrees
with this geometric explanation. No extra speed mode exists in the Java code.

A single global speed threshold would be an intentional gameplay approximation.
A geometry-aware rule using normal speed and projected probe spread could
capture the angle dependence more directly, but needs an explicit physical
response interval independent of the configured tick. This investigation does
not choose that interval, add a threshold, or introduce a hidden 20 Hz loop.

The follow-up [rotation-scaling investigation](landing-rotation-scaling.md)
isolates the fixed fallback from compression feedback without changing production
physics.

## Removed landing experiments

Both flags use the original five-unit ground/elevated-horizontal contact reach,
compression-derived candidates, equal-velocity rotation guards, integer angle
narrowing, strongest-pair selection and angle-dependent restitution. The later
[fixed-fallback follow-up](landing-rotation-scaling.md#implemented-follow-up-fixed-fallback-only)
scales only the nearly-rigid angular slew under the experimental flag.

Removed from production:

- Constrained-motion extrapolation and closest-separation angular response.
- Its previous fractional-compression normalization (already superseded).
- Post-alignment rigid support-height projection and its extra support tracking.
- Scaling the geometric five-unit contact reach by the tick duration.
- The angular model's unused rate-conversion plumbing and helper-only tests.

Retained separately justified changes include experimental inversion of the
rotated anchor centroid (tested without ground contact), elapsed-time visual
orientation following, air-control fixes, wall-response fixes, and the remaining
explicitly experimental rough-road/slope/car-collision scalings. Those are not
claimed to be qualified by this landing sweep.

A 180-case simulation regression compares ordinary and experimental first-step
contact eligibility and rebound velocities over several
rates, angles, speeds and overlaps. Actual landing/rebound/ramp tests keep their
existing assertions. Removal exposes known missing behavior rather than proving
landings fixed; the angular/overlap reproducers also remain active as known failures pending
redesign. Historical qualification in `physics-audit.md` and
`physics-testing.md` must not be read as current success claims.

Content fingerprint v37 and wire protocol 83 reject builds with the retired
experimental solver. No compatibility branch is retained.

## Historical validation immediately after removal

Java oracle verification, all four existing Rust movement/source integration
checks, the 9,728-case Rust source grouping check, protocol checks, formatting
and Clippy pass. The full simulation library has 165 passing, 29 failing and
32 ignored tests. The real-content landing sweep has seven passing, six failing
and two ignored tests. These are recorded failures, including the behavior
previous experiments had suppressed; no motion/contact tolerance was widened
and no actual-simulation reproducer was disabled to obtain a clean report.
