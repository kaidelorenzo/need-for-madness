# Large-fall rebound: height, angular motion and the velocity budget

This investigates `5af40fa`, including the preceding angular-rate adaptation
and airborne geometry fix. It adds diagnostics and an independent high-fall
Java fixture. It does **not** change production physics or bounce strength.

The saved case uses Tornado's original model, physical roll 40°, pitch 25°,
75 cm initial floor gap, equal downward wheel velocities 220, forward velocity
282 and neutral input. Power stays at 98 in the diagnostic. A high initial
velocity isolates contact without needing a particular ramp or long fall.

![Large-fall height, rotation and velocity traces](high-fall-rebound.svg)

## Measurements through the complete first rebound

Clearance is under the lowest rigid support point, not body-origin height.
Angular travel accumulates absolute, wrapped per-axis changes from first
contact through returning contact. It is not a net angle or one combined 3D
rotation. Upward velocity is the wheel mean when every wheel has reflected.

| Path | Peak clearance | Initial upward velocity | Roll / pitch travel | Initial wheel reflections complete |
|---|---:|---:|---:|---:|
| Java-verified source | 846.48 cm | 103.00 | 68.00° / 57.00° | 96.36 ms |
| Ordinary 21 Hz | 854.86 cm | 103.02 | 68.00° / 57.00° | 95.24 ms |
| Experimental 21 Hz | 761.98 cm | 102.74 | 75.39° / 64.46° | 95.24 ms |
| Experimental 60 Hz | 295.69 cm | 73.43 | 58.33° / 43.33° | 50.00 ms |
| Experimental 120 Hz | 489.39 cm | 83.99 | 59.75° / 45.31° | 50.00 ms |
| Experimental 240 Hz | 235.25 cm | 58.42 | 57.31° / 44.46° | 350.00 ms |

The 120 Hz height is 42% below Java, and 36% below experimental 21 Hz.
The non-monotonic 60/120/240 Hz results implicate contact sequencing, rather
than a single missing constant multiplier. At 240 Hz one wheel still reflects
much later, at a geometrically reachable recontact. Removing the remote kick
has not established that the remaining timing feels right.

The source high-fall trace is independently generated from the pinned Java
`Mad.drive` and original stunt bookkeeping. All 63 updates and seven phases
per update are checked against Rust source mode (441 phase samples). The
traced Java subclass checks itself against the uninstrumented source each
update. This extends the existing lower-fall trace instead of assuming that
ordinary 21 Hz Rust is identical to Java.

## Most of the impulse deficit is caused by contact angle

Java's large update reaches three corners before evaluating contact response;
all three use the original 40°/25° pose. High-rate contacts are staggered and
rotation changes the pose supplied to the later responses.

| Path / wheels | Incoming roll / pitch | Incoming downward velocity | Outgoing upward velocity |
|---|---:|---:|---:|
| Java wheels 1, 2, 3 | 40° / 25° | 227.00 | 126.02 each |
| Java wheel 0 | 5° / 1° | 234.00 | 54.96 |
| 120 Hz wheel 3 | 40° / 25° | 222.42 | 123.47 |
| 120 Hz wheels 1, 2 | 16.06° / 9.19° | 226.05 | 78.08 each |
| 120 Hz wheel 0 | 7.74° / 6.02° | 227.26 | 63.60 |

The original floor response is:

```text
factor = max(bounce + min((abs(sin(roll)) + abs(sin(pitch))) / 3, 0.4), 1.1)
vertical_velocity -= abs(vertical_velocity * factor)  // if incoming > 0
```

Later high-rate contacts see a flatter car and a weaker factor. Total rotation
alone hides this difference: the important observation is the pose **when each
wheel reflects**. No restitution multiplier was removed by the ghost-contact
fix; its geometry changes the sequence and therefore the inputs to this rule.

The measured wheel-mean velocity budget closes:

| Contribution | Java source | Experimental 120 Hz |
|---|---:|---:|
| Initial downward velocity | +220.000 | +220.000 |
| Gravity through completion | +14.000 | +7.264 |
| Contact impulses | −337.002 | −311.259 |
| Grip and post-solver changes | 0.000 | 0.000 |
| Final mean velocity | −103.002 | −83.995 |

There is no unaccounted damping term. Of the 25.743-unit contact-impulse gap,
21.147 comes from the changed angle-dependent factors and 4.596 from different
incoming velocities. This decomposition holds each observed incoming velocity
fixed when comparing factors; it is not a proposed angle override. Less gravity
before completion compensates 6.736 units, leaving the measured 19.007-unit
upward-velocity difference.

## Height also includes projection and a source reconstruction error

Following the support centroid distinguishes genuine velocity-driven motion
from positional effects. For Tornado, the longitudinal anchors average to
−46 cm. Java reconstructs origin Y by subtracting only the rotated `grat`
offset from the patch mean; it omits the rotated anchor-centroid contribution.
Rebuilding the support points therefore adds `46 * sin(pitch)` to centroid Y
on every update, apart from integer narrowing. Negative pitch adds upward
motion that is not represented by the mean vertical velocity. Experimental
`reconstruct_origin` already corrects this coordinate error.

From completion of the initial reflections to the sampled clearance apex:

| Height ledger | Java source | Experimental 120 Hz |
|---|---:|---:|
| Floor minus support-centroid Y after initial reflections | 90.11 cm | 16.62 cm |
| Upward centroid travel from integrated velocities | 696.03 cm | 496.33 cm |
| Additional upward centroid travel from reconstruction | 101.17 cm | ≈0 cm |
| Subtract lowest-point offset from centroid at apex | 40.83 cm | 23.56 cm |
| Peak lowest-point clearance | 846.48 cm | 489.39 cm |

The ledger accounts for the measured height gap without a fitted bounce
coefficient. The starting-centroid difference includes Java's much larger
penetration projections and the different contact-completion times. It should
not be interpreted as missing ballistic acceleration. Restoring the source
origin error to gain about a metre of clearance would reintroduce a bug.

## The recent geometry fix did regress the smaller saved bounce

Repeat the same setup at downward velocity 80:

| Path | Peak clearance | Initial upward velocity |
|---|---:|---:|
| Source | 82.94 cm | 29.36 |
| 120 Hz before the geometry fix | 73.42 cm | 31.02 |
| 120 Hz after the geometry fix | 33.94 cm | 22.04 |

For the 220 case, the geometry fix improves the measured rebound from 337.39
to 489.39 cm and removes the unreachable delayed impulse. The old 337.39 cm
trajectory includes that invalid late kick, so it is not a clean baseline.
The smaller 80 case had no such remote impulse in this window; its loss is a
real regression relative to the earlier bounce work. The new regression's
requirement that a rebound merely exists was too weak to reveal that tradeoff.

## Next implementation target

Investigate the coupling between the free-flight rigid predictor, compliant
near-support points and contact-induced rotation. At 120 Hz, the large-fall
trace projects an already-reflected corner again on tick 3: mean translation
moves the predicted rigid corner into the floor, although that corner's stored
vertical velocity is upward. This changes roll from 33.91° to 16.23° without a
new reflection impulse, before the next two wheels hit. The predictor fixed
unreachable contacts, but geometry and stored wheel rates still represent
different motions at this boundary.

A useful next change must preserve reachable initial-contact behavior in the
smaller fall while preventing the large fall's remote contact. Qualify both
cases together, including contact angles, impulses, centroid movement and
whole-rebound height/rotation. Do not choose a global restitution multiplier,
restore erroneous origin drift, or force the last wheels to use recorded Java
angles. Later genuine recontacts must remain possible. No new production
adaptation is selected by this investigation.

## Reproduce

```sh
cargo run -p nfm-tools -- oracle reference/multiplayer-java
cargo test -p nfm-sim --lib high_fall_solver_phases
cargo test -p nfm-sim --lib report_high_fall_rebound -- --ignored --nocapture
```

The report writes `nfm-high-fall-{summary,phases,impacts,budget}.csv` under the
system temporary directory. It covers five poses, three fall speeds, two
forward velocities and six timing paths. The impacts/budget files isolate the
saved 220/282 combined-angle case. The source runner additionally accepts
`model descent forward ticks roll pitch` arguments for narrow investigations;
omitting extra arguments preserves the existing fixture exactly.

Validation: the complete Java fixture verifier, the new full-rebound phase
comparison, the existing slanted-impact report, formatting and strict Clippy
checks pass. The simulation library reports 198 passed, 12 pre-existing
failures and 43 ignored, with the same failing names as before this diagnostic
change. Production physics and network compatibility are unchanged.

## Contact-phase and support follow-up

The [phase sweep and support fix](contact-phase-and-support.md) samples source
contact timing at fixed incoming speed, records rejected rotation trials, and
removes grip applied after leaving support. It improves upright rate agreement
but does not resolve the angled rebound deficit described here.
