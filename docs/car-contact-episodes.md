# Moving car-contact comparisons

`CarContactEpisodeRunner` calls the pinned Java `Mad.colide` in both directions,
then `Mad.drive`, matching the game's phase order. It loads the original RAD wheel
geometry and source handling for Tornado Shark, Mighty Eight, M A S H E E N,
Radical One and Dr Monstaa, each meeting Tornado Shark head-on on flat ground.
Both cars have full power; inputs are neutral after the prescribed launch.

The geometry-only run records 21 updates, and the deformation run records eight.
The latter loads the original authored body vertices and compares damage totals
as well as motion. Both phases record pose, internal rotation, heading, wheel
velocities and driving speed: 290 observations in total. The Rust source-step
test compares all recorded values exactly, allowing equivalent signed zeros.
Power rewards, destruction transitions, rendering and complete races are outside
this fixture; those retain their separate tests.

## Qualified source repair

The Masheen geometry-only encounter, update four, reproduces Java's reverse-travel
angle bug. Float squaring gives a cosine of approximately -1.0000000082. Java's
`acos` returns NaN and its integer conversion reports a forward heading of zero.
The port had already clamped the cosine, but did so even without bug fixes.
The clamp now belongs to `java_bug_fixes`: the source path retains Java's finite
zero result, and the repaired path returns 180 degrees. The default repaired
behavior is unchanged. Content agreement advances to v95.

## Higher-rate launch remains open

The phase trace separates upward velocity added by car contact from subsequent
gravity and support. In the saved full-mesh Mighty Eight head-on encounter:

| Measurement | 21 Hz experimental | 120 Hz experimental |
| --- | ---: | ---: |
| Samples applying lift | 3 | 13 |
| Last lift sample, seconds | 0.143 | 0.108 |
| Total upward velocity added by contact, authored units | 61.77 | 42.81 |
| One-second launch height, cm | 223 | 94 |

Java's geometry-only run reaches 234 cm. The smaller high-rate launch is not
simply a weaker horizontal impulse: the source conditional transfers and initial
damage retain their strength. The duration and multiplicity of overlapping probe
pairs differ as the cars move between calls. Coarse sampling integrates more lift
in this encounter. This evidence does not determine a universal correction factor.

A candidate kept full lift whenever the call transferred horizontal momentum,
and integrated lift otherwise. It was removed: small transfers during continuing
contact are not new impacts. That event definition repeatedly reapplied a launch
kick, producing an approximately 818 cm high-rate launch in the saved encounter.
Adding a fitted threshold would not establish the missing event semantics.
No collision force, damage threshold or contact cooldown was changed.

## AI work alongside the contact investigation

Campaign ordinary opponents now use the same role-preference resolver as
Freeplay. The boss retains its authored role and explicit profiles override
automatic assignment. Fragile cars no longer receive an excluded hunter role
solely because of their random roster position.

Opportunistic admission estimates exchange capacity from remaining health and
handling coefficients. Shared traffic guidance passes stronger cars and physical
wrecks, maintaining the passing path after matching their speed. Ambushers use
racing-line attacks as fallback instead of turning back through the grid before
setting up. Fast combat eligibility checks use the cached task's actual profile
slot and current observations; old frozen plans cannot keep an invalid attack
alive. Owner identity is included in rollback state and its digest.

Passing waypoints also screen both sides against additional traffic and walls.
The existing primary-threat evasion remains responsible for the original car;
the linear space estimate does not replace it with an impact proof. Starting-grid
broad footprints can overlap, so separating paths are allowed without deepening
that overlap. An occupied side is rejected; if both sides are blocked, the driver
follows/brakes. Same-direction obstruction queries use the existing traffic
horizon, including continued lane blockage after matching the leader's speed.

Focused real simulations cover passing a moving Masheen and its wreck at 21/120
Hz, admission against healthy versus damaged opponents, live cancellation,
repeated combat configurations and snapshot resimulation. These are local
qualifications. The complete Masheen opening-pack reports still need work;
multi-car maneuver prediction and repeated contact must be investigated together.
In the six saved default-fix 120 Hz cases, openings with any elimination by two
seconds decrease from five to two. Four now keep the complete field through that
window. This is a small fixed set, not broad AI qualification. At 21 Hz, stage 22
seed two still eliminates five cars by two seconds; several 10-second runs also
remain destructive. Later totals include simulation after a possible race end,
so the report prints first-/second-second counts separately.

```sh
cargo run -p nfm-tools -- oracle reference/multiplayer-java
cargo test -p nfm-sim --all-features moving_car_contact_phases_match_java
cargo test -p nfm-sim --all-features report_moving_car_contact_phases -- --ignored --nocapture
cargo test -p nfm-content --test opening_pack -- --ignored --nocapture
```

## Exposure and traffic follow-up, 2026-11-14

Test-only observations now record each directed probe pair's before/after
channels, transfer axes, sustained lift and damage. An active regression checks
that capturing them leaves the complete simulation snapshot, including RNG,
unchanged. It also accounts for the directed pairs' damage and vertical-channel
changes before the following drive pass. None of this instrumentation exists
in production builds.

The [80-case exposure inventory](measurements/car-contact-exposure-2026-11-14.csv)
uses five original cars, with/without authored damage vertices, four rates and
two support conditions. The air control translates both cars 100 metres up;
it does not change their relative starting geometry, velocities or handling.
These two-second episodes call collision and drive directly and deliberately
exclude race-end rules; they are not a pack-survival benchmark.

For the saved Mighty Eight encounter with authored geometry:

| Measurement | 21 Hz, floor | 120 Hz, floor | 21 Hz, air | 120 Hz, air |
| --- | ---: | ---: | ---: | ---: |
| Contact samples, ms | 142.86 | 108.33 | 142.86 | 108.33 |
| Directed probe-pair samples | 25 | 99 | 25 | 99 |
| Horizontal transfer branches | 7 | 9 | 5 | 5 |
| Summed mean-channel lift | 61.77 | 42.81 | 61.77 | 42.81 |
| Attacker / target contact damage | 546 / 1,276 | 546 / 1,276 | 536 / 1,272 | 536 / 1,272 |

The lift difference survives removing ground support. The additional floor-side
transfers are not its cause. Damage is identical across the four tested rates
within each support condition; multiplying damage or all collision impulses by
the timestep would change a working case to compensate for a separate effect.

Two component controls check the current lift extension independently of launch
height. A motionless fixed overlap integrates the same load under subdivision.
A prescribed constant-velocity crossing compares the actual collision samples
with the analytic duration of each probe pair inside the source envelope. The
sampled load approaches that geometric integral within the derived rectangular
sampling-error bound, including different initial sampling phases. This is
evidence for the elapsed-load calculation, not proof that a continuous load
reproduces every intended finite-update launch.

Masheen is a different case: its `lift` and `revlift` are zero. The saved
floor encounter produces 47 transfer branches and 34,193 combined damage at
21 Hz, versus 57 branches and 51,989 damage at 120 Hz. At 60 Hz it produces
124 branches and 91,546 damage. These counts are not a simple factor of tick
rate. The repeated transfers persist in the air control (42 and 51 branches at
21/120 Hz), so ground grip alone does not explain them. Subsequent investigation
must isolate transfer eligibility, relative geometry and repeated encounters;
there is no supported universal lift/damage multiplier here.

### Campaign combat ablation and overtaking

The [campaign controls](measurements/campaign-combat-ablation-2026-11-14.csv)
use stages 21/22, seeds 0–2 and 21/120 Hz. Removing only Combat/Ambush goals
preserves the roster and other profile settings. It does not consistently
reduce losses and often increases them: ordinary race-path convergence can
still produce a destructive pile-up. This rules out deliberate attacks as a
sufficient explanation, not as a possible contributor.

An overtaking-space defect was identified independently of those aggregate
results: candidate routes excluded the car being passed while checking other
traffic. They could therefore qualify a line through the primary obstruction.
Normal overtaking now checks that car too, allowing separation from an already
overlapping footprint without requiring an impossible instantaneous clearance.
For oncoming emergencies, a route can remain useful without reaching full
preferred clearance; it must improve the predicted miss distance compared with
staying on the current path. Other traffic and wall checks still apply.
The calculation reuses the existing constant-velocity closest-approach query;
it adds no vehicle rollouts, timers or background scheduling policy.

Component tests cover cutting through the primary car and separating overlap.
Existing tests retain oncoming evasion, interruption of checked commands,
strong-car/wreck passing and rollback. Race content agreement advances to v96;
the wire schema stays at 144.

The complete pack results remain mixed. With combat enabled, four-second
elimination totals across the six saved cases change from 11 to 10 at 120 Hz
and 18 to 15 at 21 Hz. High-rate cases with an elimination by two seconds
increase from two to three. These are descriptive fixed-seed observations,
not a general improvement claim: the four-second windows include continued
neutral simulation after a possible race end. Dense-pack survival remains open.

### Delayed rebound follow-up

The existing Java/source, 21 Hz and 120 Hz landing controls were rerun. In the
saved full-model combined-angle high fall, source rear/front reflections occur
at approximately 482/530 ms. The adapted 21 Hz front pair reflects together at
667 ms. At 120 Hz the third wheel reflects at 683 ms, but the final wheel does
not reflect until 1,125 ms.

A new active regression follows this entire second-rise episode. The car first
rises after the third reflection, begins falling again, then rises when the
pending corner actually reaches the floor band. At that last event the other
three channels are unchanged, and the complete change in mean vertical velocity
is exactly the pending corner's reflection divided among four channels. Body
reconstruction adds no impulse. The delay reproduces with neutral input; trick
controls are not required.

This strengthens the reproduction and excludes a deferred body kick; it does
not resolve the unwanted handling. The stretched-pair/minimum-turn and temporary
probe reconstruction mechanism remains documented in
[the initial-compression investigation](initial-landing-compression.md).
The existing optional stretch response remains separate. No restitution,
compression, source-bug flag, default motion model or contact-force coefficient
was changed in this follow-up.

```sh
cargo test -p nfm-sim --all-features exposure -- --include-ignored --nocapture
cargo test -p nfm-content --test opening_pack report_opening_combat_ablation -- --ignored --nocapture
cargo test -p nfm-sim --all-features late_second_rise
cargo test -p nfm-sim --all-features report_native_phase_rate_ablation -- --ignored
```

Verification: the complete simulation and content suites pass (593 simulation
unit tests, 36 simulation integration tests and 136 content tests). Strict
Clippy passes for both crates, all targets/features. The Java oracle was rerun
against the pinned source and verifies the existing fixtures without rewriting
them. The descriptive exposure/combat reports and three existing landing/clock
reports were also executed; they are not counted as gameplay acceptance tests.

## Separating-contact repair, v97

The subsequent [independent Java reproduction and repair](separating-car-contact.md)
identify a source defect behind repeated impacts. The source comparison now
qualifies 370 phase observations. The repair remains separate from the optional
[free-motion stretch correction](stretch-response.md); neither result establishes
that every high-rate launch or delayed rebound is resolved.
