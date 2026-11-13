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
