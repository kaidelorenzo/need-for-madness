# Slanted landing: phase-by-phase discrepancy

This investigation originally changed diagnostics only. The tables below record
the pre-fix experiment; the resulting [authored angular-rate change](authored-angular-rate.md)
now replaces its free-response clock. The report commands produce current results. It narrows the remaining bounce-height gap
after the [contact-direction fix](contact-rotation-direction.md).

## Check the observation boundary first

The case is Tornado, physical roll 40 degrees and pitch 25 degrees, initial
vertical velocity 80 source units/update, initial normal gap 75 cm, neutral
input and a flat floor. Java and Rust start at the same integral body position.
Power is held at 98, and deformable panels are omitted in both paths.

The Java adapter subclasses the extracted `Mad`, inserting observation calls
into the unchanged `drive` body. Its state is checked against an uninstrumented
`Mad` after every update. The source-version guard and exact marker counts
reject a changed extraction boundary. The source Rust test matches all 84
observations over twelve updates, including positions, velocities, support
flags and points at seven boundaries:

1. Entry.
2. Free integration, before traction/grip.
3. Immediately before collision response.
4. Projected points and outgoing velocities.
5. Alignment, before full-support pose snapping.
6. Reconstructed body and rigid points.
7. End of simulation update, including stunt/recovery bookkeeping.

This separates a source-port error from a high-rate adaptation difference for
this specific case. It is not exhaustive physics parity.

## The impulse gap occurs at the middle pair

Java and the 120 Hz experiment have three initial impact events, not a
four-wheel simultaneous impact. Wheel numbers below are zero-based. Upward
speed is positive in this table; the underlying traces retain source-space
signed velocity, where upward is negative.

| Path/event | End of update | Wheels | Incoming roll / pitch | Incoming downward speed | Outgoing upward speed |
|---|---:|---|---:|---:|---:|
| Java 1 | 48.18 ms | 3 | 40 / 25 degrees | 87.00 | 48.30 |
| 120 Hz 1 | 41.67 ms | 3 | 40 / 25 degrees | 86.05 | 47.77 |
| Java 2 | 96.36 ms | 1, 2 | 22 / 13 degrees | 94.00 | 37.59 each |
| 120 Hz 2 | 108.33 ms | 1, 2 | 4.59 / 2.50 degrees | 95.74 | 23.09 each |
| Java 3 | 144.55 ms | 0 | 2 / 1 degrees | 101.00 | 21.96 |
| 120 Hz 3 | 116.67 ms | 0 | 0.97 / 4.99 degrees | 96.95 | 22.75 |

The first impulse is close. At the middle pair, the fine simulation hits harder
but rebounds much less. The existing angle-dependent effective restitution is
about 0.400 in Java versus 0.241 at 120 Hz. No separate velocity damping is
needed to explain these outgoing values.

The complete mean-velocity ledger through the last initial impact closes:

| Source-space mean velocity contribution | Java/source | 120 Hz |
|---|---:|---:|
| Initial downward velocity | +80.000 | +80.000 |
| Gravity during observed updates | +21.000 | +16.950 |
| Traction/grip change | 0 | 0 |
| Collision impulses | -130.358 | -122.797 |
| Subsequent bookkeeping change | 0 | 0 |
| Final mean vertical velocity | -29.358 | -25.847 |

The middle pair accounts for about 6.38 of the 7.56-unit deficit in the mean
collision impulse. The shorter time to the final impact offsets about 4.05
units through reduced gravity accumulation. Gravity is already scaled correctly
in this scenario; there is no unexplained loss later in the update.

Running the experimental solver at an exact authored step, as a diagnostic,
leaves the middle-pair pose around 21.99 / 12.75 degrees and its outgoing speed
around 37.45. This is close to Java. The large deviation emerges as the step
is subdivided.

## Isolate rotation without any new contact

Take Java's exact state immediately after the first impact: roll 22 degrees,
pitch 13 degrees, vertical velocities approximately `[87, 87, 87, -48.30]`.
Translate it away from the ground, preserve its velocities and integration
state, and run the current experimental response for one authored time unit
(48.18 ms). Every projected-phase sample is checked to have no contact.
Subdivisions here are diagnostic clocks, not changes to supported game rates
or a hidden source-frequency update loop.

| Subdivisions of the same elapsed time | Final roll | Final pitch | Final mean downward velocity |
|---:|---:|---:|---:|
| 1 | 21.000 degrees | 12.000 degrees | 60.176 |
| 2 | 7.994 degrees | 4.523 degrees | 60.176 |
| 6 | 3.864 degrees | 2.588 degrees | 60.176 |
| 12 | 2.128 degrees | 1.119 degrees | 60.176 |
| 24 | 0.954 degrees | 0.461 degrees | 60.176 |

The first substep alone changes the inferred roll rate from 1 to about 43.7
degrees per authored time unit, before reconstructing the body. The vertical
motion is essentially identical, but the fine run rotates most of the way flat
before another collision can occur. This isolates a large
finite-step difference in the current free-compression response, independently
of the next contact's scheduling and restitution.

The [experimental response clock](compression-response-clock.md) uses, ignoring
small rigid-pose rounding error:

```text
free_shortening = A h - B h²
response_shortening = h * free_shortening = h² (A - B h)
angle = asin(sqrt(clamp(response_shortening, 0, 1)))
```

For the longitudinal pair 1–3 in this state, `A ≈ 0.3013`, `B ≈ 0.4486`.
For transverse pair 2–3, `A ≈ 0.7598`, `B ≈ 1.0831`. At `h = 1`, both
expressions are negative: the freely moving endpoints have already separated
again, and the source uses its weak one-degree response. At `h = 1/6`, both
are positive and generate a much stronger correction. Subsequent small steps
repeat from the newly rotated geometry.

The earlier continuous-limit derivation was tested with gentle relative wheel
velocities. This rebound has a difference of about 135.3 units/update, where
the quadratic endpoint-motion term is large enough to change the branch. A
well-behaved small-step limit does not establish that this rate law retains the
source's angular strength through such a rebound.

This is the next response law to revisit. The experiment is descriptive, not
an acceptance rule demanding identical Euler angles across rates. It does not
justify forcing a particular bounce height, or replacing one clock term without
checking the others.

## The contact margin is not the main explanation

At 120 Hz the first wheel enters the five-unit reach while still about 3.14 cm
above the floor; Java first samples it about 11.54 cm below the floor. That is
an earlier phase difference worth checking. A temporary actual-penetration-only
experimental contact rule delayed the fine impulse by one tick but left the
middle-pair pose near 4.61 / 2.40 degrees. Clearance increased only from about
50.65 cm to 52.30 cm, far short of Java's 82.94 cm. That trial was removed;
production contact eligibility is unchanged.

## Height and penetration are not just a velocity problem

When all four probes have first rebounded, Java's reconstructed probe centroid
is about 36.0 cm above the floor versus 4.16 cm at 120 Hz. These events occur at
different times. Even at neighboring fine steps bracketing Java's 144.55 ms,
the fine centroid is only about 18.1–21.8 cm above the floor. The gap is already
present through the contact wave, before reaching the apex.

At the last initial impact, Java's projected probe centroid is y=214.22 and its
reconstructed centroid y=213.99. The fine values are both y=245.84. Thus that
centroid gap already exists before the final reconstruction; it is not a large
hidden translation introduced at that stage. But the fine reconstruction does
put its lowest corner at about y=262.50, giving the known 12.5 cm penetration.
Preserving a centroid does not ensure every reconstructed corner clears the
surface.

Post-wave centroid rise is about 57.4 cm in Java and 47.3 cm at 120 Hz. The peak
centroid-to-lowest-probe difference is also different (about 10.4 versus 0.8 cm).
Together with the different height at the end of the contact wave, these account
for the observed roughly 83 versus 51 cm lowest-probe clearance. Probe centroid
is an observer metric, not a claimed physical center of mass.

## Reproduce

```sh
cargo run -p nfm-tools -- oracle
cargo test -p nfm-sim --lib slanted_solver_phases
cargo test -p nfm-sim --lib report_slanted_contact_stages -- --ignored --nocapture
cargo test -p nfm-sim --lib report_post_impact_free_rotation_subdivision -- --ignored --nocapture
```

The phase report writes `/tmp/nfm-slanted-steps.csv`, plus `.impacts.csv` and
`.budget.csv` side reports. The budget checks its sum against the observed final
mean velocity. Native mode uses exact source time, not rounded 21 Hz. The Java
fixture is generated from the pinned source and does not require Java to run
the Rust source-trace check later. Full runtime traces remain outside the repo.

Java oracle checks and the new phase comparison pass. The all-feature simulation
suite has 179 passing, 25 known failing and 39 ignored tests; there are no newly
failing names. Clippy passes. No trajectory thresholds, production physics,
protocol versions or settings were changed by this investigation.
