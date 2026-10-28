# Weak car impacts, dirt-ramp launches and delayed landing kicks

These investigations follow enabling experimental physics by default. The
collision and slope changes below retain the original response formulas;
they remove two unsupported timestep conversions. They do not change the
[authored angular-rate fix](authored-angular-rate.md), restitution or bounce stats.

## Car impacts: a discrete impulse was multiplied by elapsed time

The experimental caller passed `h = authored_hz / tick_hz` into every car
collision push, reverse push, lift and damage calculation. At 120 Hz this is
about 0.173. The source clamps a horizontal push to 300 before converting it
to damage. For Tornado, even that maximum becomes approximately
`300 * h * 1.3 * 1.27 * 0.75 = 64.3` at the damage threshold, below the required
100. Thus strong hits could transfer little momentum and cause no deformation,
while presentation's damage-driven crash sound had no event to play.

Car collision response now runs the original discrete calculation at every
rate. The timestep argument and redundant wrapper were removed. The source
wheel-pair ordering, dominance, clamping, thresholds, random draws and repeated
overlap response remain intact. There is no artificial contact latch or new
cooldown. Persistent high-rate overlap still merits playtesting; this change
does not qualify all multi-car outcomes as identical across rates.

The actual-simulation first-impact test now checks matching impulse and damage
at 20, 21, 30, 60, 120, 144 and 240 Hz. It failed under the previous scaling.
Original same-car and mixed-car Java collision fixtures continue to pass, as
does seeded multi-player restore/replay. Three previously failing AI collision
scenarios also pass without changing AI parameters.

## Dirt ramps: penetration is not a measured velocity change

Both slope branches subtracted `penetration / divisor / h` from vertical wheel
velocity. The division by `h` assumed the penetration represented a sampled
velocity change. In fact it includes existing geometric overlap, rotation and
reconstruction error as well as this tick's integrated displacement. Shrinking
`h` amplified a fixed overlap into a larger upward kick. For motion-induced
penetration, smaller steps already change the geometric feedback itself.

Both branches now retain the source `penetration / divisor` response, without
converting it into a rate. Heading-change normalization, which really observes
an integrated angular change, still uses its separate rate conversion. No
launch ceiling, restitution multiplier or fitted ramp constant was introduced.

An actual stationary car overlapping a tilted plane reproduces the defect
without a whole jump: the old 60 Hz lateral response is -31.30 versus -14.03
at the authored interval. The active regression covers lateral and longitudinal
slopes. Starting geometry and zero velocities are held fixed; the allowed
response difference is bounded by gravity's changed integrated displacement
`7 * abs(1-h²)`, plus numerical tolerance. The old engine fails, and the restored
source feedback passes. This bound is derived from the isolated setup, not a
landing-height acceptance budget.

The descriptive report also drives the original ramp assets and the complete
NFM 2 stage 1 layout (stage file 11), in both directions, with Tornado and full
throttle. For the small dirt bump, full-speed six-second windows give:

| Layout / heading | Java-reference Rust | Previous 120 Hz | Updated 120 Hz |
|---|---:|---:|---:|
| Isolated offbump | 576 cm | 1,629 cm | 567 cm |
| Stage 11, heading 0 | 577 cm | 1,629 cm | 567 cm |
| Stage 11, heading 180 | 418 cm | 6,111 cm | 382 cm |

At 240 Hz the reverse stage case falls from 26,028 cm to 747 cm; Java is still
418 cm, so this is not complete cross-rate qualification. Full-stage windows
can include subsequent contacts; they are observations, not single-impact
parity claims. The low-rate source path is unchanged. Reports also include the
standard ramp and both larger dirt ramps at two approach speeds. Removing the
conversion changes their launches too; no special case selects a track/model.

## Delayed second kick on flat ground: initial low-speed investigation

The report separates free integration, grip correction and actual collision
impulses, and compares physical and visually followed support heights. It runs
upright, 15/45-degree banked, side-on and combined landings on a flat floor,
at stationary and full-speed horizontal motion, with neutral controls.

These traces show staggered wheel impulses and subsequent genuine recontacts,
including in the original source path. They have not established an additional
upward impulse after the car has fully separated and is moving away. They do
not reproduce or dismiss the reported playtesting symptom. No landing change
was added to hide it; active trick inputs, the exact landing pose, and the
rendered trajectory remain avenues for a closer reproduction.

The [higher-fall follow-up](high-fall-ghost-contact.md) now reproduces a
remote last-corner impulse at downward velocity 220. Its fix predicts coherent
airborne contact geometry while retaining source wheel response near support.
The exact reproduction and a 120-case reachability/rebound regression now pass.
See that follow-up for evidence and remaining limits.

## Reproduction

```sh
cargo test -p nfm-sim --lib static_slope_overlap
cargo test -p nfm-sim --all-features --lib new_car_contact_applies
cargo test -p nfm-sim --all-features --lib collision::tests
cargo test -p nfm-sim --test cooperative
cargo test -p nfm-sim --lib report_dirt_ramp_launch -- --ignored --nocapture
cargo test -p nfm-sim --lib report_delayed_bounce_contacts -- --ignored --nocapture
```

The last report writes `nfm-delayed-bounce.csv` in the system temporary directory.
Maximum height observations are not new assertions. The full simulation library
reports 197 passed, 12 existing failures and 42 ignored, with no new failing names
relative to the preceding revision (excluding the fixed ghost-contact test). Content fingerprint v43
and protocol 90 reject mixed physics builds.
