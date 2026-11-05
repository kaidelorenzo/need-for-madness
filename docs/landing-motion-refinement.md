# Optional landing motion refinement

`[race] landing_rotation = "compression_with_motion"` selects an intentional
change to contact rotation. The default remains `"compression"`. This is neither
a source-bug claim nor a missing timestep multiplier. The Java comparison path,
source compression formula and existing scaling options remain available.

Try it with:

```sh
cargo run --release -p nfm-game -- examples/races/landing-motion.toml
```

## Purpose and mechanism

The [matched landing study](landing-manifestation-comparison.md) found a real
rate-dependent change: a tilted fast fall can produce two separated rises at
120 Hz, while Java and 21 Hz usually produce one broad rise. Source unequal-channel
compression can select very little rotation even while temporary wheel channels
move strongly in opposite vertical directions. Rigid reconstruction then leaves
a descending channel far above the ground. It eventually contacts after the
other channels have already started rising and falling again.

The refinement keeps source compression and adds a geometric angular candidate
for opposed-channel edges during an unfinished contact response:

1. An actual terrain reflection starts the response. Four bits record which
   channels were descending before that contact.
2. Each bit clears as its channel stops descending. Averaging the channels on
   trick entry, or self-righting, discards the old relative-motion response.
3. For a pitch or roll edge containing an unresolved channel and an opposing
   channel, project the actual temporary edge displacement onto its rotational
   tangent. With original edge `r`, corrected edge `r'`, and unit axis `a`,
   `t = a × r`, and the candidate angle is
   `atan2((r' − r) · t, t · t)`.
4. Use that candidate only when its magnitude exceeds the source-selected
   angle on that axis. Existing physical/source angle conventions still apply.

The denominator deliberately uses the squared original tangent length. Treating
axial edge collapse as a finite direction change produced a false near-half-turn
in the first prototype. The current formula only uses transverse displacement.
Travel already includes the timestep; there is no additional multiplier or tuned
speed, angle, bounce or duration threshold.

Channels still reflect immediately on their own real contacts. There are no fake
contacts, deferred impulses, retained wheel positions, impact grouping, slow
subclocks or requirement that all four wheels touch. Partial contacts and rebounds
remain possible. Restitution is unchanged, although the changed attitude can
change its existing angle-dependent value. After the response resolves, ordinary
source rotation resumes; gravity cannot reopen it without another real contact.
The four bits are saved and hashed with rollback state.

## Observations

The following are bounded synthetic flat-floor observations, not estimates of
normal gameplay frequency. Conditions match the source study: Tornado Shark,
neutral controls, fixed forward channels and initial power, with starting
clearance varied by one centimetre. The measure counts completed-tick mean-channel
upward reversals until all channels have first reflected.

| Initial roll / pitch, descent ± spread | Rate | Multiple reversals, compression → motion |
| --- | --- | --- |
| 0° / 55°, 60 ± 0 | 21 | 0/240 → 0/240 |
| 0° / 55°, 60 ± 0 | 120 | 0/240 → 0/240 |
| 40° / 25°, 60 ± 30 | 21 | 115/240 → 54/240 |
| 40° / 25°, 60 ± 30 | 120 | 8/240 → 0/240 |
| 20° / 65°, 125 ± 30 | 21 | 2/240 → 0/240 |
| 20° / 65°, 125 ± 30 | 120 | 240/240 → 0/240 |

In the recorded 20 m fall at 120 Hz, final initial reflection moves from 1,125 ms
to 650 ms after release (first contact is 575 ms). Rise above the lowest centroid
in the response increases from 1.79 m to 8.30 m; the matched Java observation is
9.70 m and default 21 Hz is 8.44 m. The 75 cm combined-angle case moves its last
reflection from tick 52 to 15, with first contact at tick 3.
These heights are outcomes of changed contact motion, not calibration targets.

![Landing motion comparison](landing-motion-comparison.svg)

The phase sweep and side/inverted pose matrix produced no shared abrupt-motion
alarms. Symmetric flat descents retain identical snapshots across the two options
at 21, 120 and 240 Hz. Tests also restore an actively pending response and compare
every following state, and verify that completed responses leave subsequent free
flight identical to the compression path when started from the same state.

This deliberately changes some tilted landings, including at 21 Hz. It does not
establish universal Java parity or unchanged handling. Slopes, ledges, steering,
tricks and car collisions still need interactive qualification. An earlier broad
prototype reacted again near the apex; the pending-channel lifetime specifically
removes that overreach. No default behavior is changed pending playtesting.

## Reproduce

```sh
cargo test -p nfm-sim landing_rotation
cargo test -p nfm-sim manifestation::candidate
cargo test -p nfm-sim manifestation::candidate -- --include-ignored
```

The ignored reports write CSV files under the system temporary directory:
`nfm-mixed-pair-turn-candidate.csv`, `nfm-mixed-pair-candidate-grid.csv`,
`nfm-mixed-pair-pose-matrix.csv`, and `nfm-motion-landing-trajectories.csv`.
They are observations rather than prescribed high-rate parity targets.

The canonical state checksum now includes the pending bits, including a zero byte
on the compression path. The Rust checksum fixture was refreshed only after
omitting that byte recovered all 549 previous stage-1 checksums. The independent
Java measurements and source fixtures were not changed.
