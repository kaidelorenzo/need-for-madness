# Probe-history candidate diligence

This follows the [probe-adaptation investigation](probe-adaptation-investigation.md).
All policies and overrides here are research controls compiled only in tests.
Runtime/defaults, production snapshots, hashes and agreement remain unchanged
(v107 / wire 146). These are adapted Rust comparisons, not new Java bug claims.

## Scope and method

Compare fresh probes, continuous carry, nominal 20 Hz periodic regeneration
(every phase), and source-step relaxation at 21/60/120/240 Hz. The five boundary
scenes cover an oblique falling wall encounter, driving off an elevated finite
platform, landing across its side edge, steering through the authored dirt ramp,
and holding trick+Up+Down after reaching that ramp's crest. Each lasts three
seconds. The suite produces 170 runs per interpretation:

1. World-space retained residual, existing rigid-reference free angular response.
2. Residual transported with the body's frame between updates.
3. World-space residual with free compression measured from the carried probes.

No parameters or motion-alarm tolerances were fitted. Contact counts, corner
overlap and rotation are observations, not gameplay success requirements.
The probes remain temporary query geometry; the rigid body still updates every
physics tick. Source gravity, restitution and compression curves are unchanged.

## Boundary results

At 120 Hz, representative fresh / relaxed / continuous controls give:

| Scene | Measurement | Fresh | Relaxed | Continuous |
| --- | --- | ---: | ---: | ---: |
| Wall | Maximum front-face penetration | 0 cm | 0 cm | 0 cm |
| Platform edge departure | Maximum rigid corner intrusion | 0.2 cm | 0 cm | 0 cm |
| Partial platform landing | Maximum rigid corner intrusion | 4.6 cm | 2.8 cm | 2.4 cm |
| Steering ramp | Maximum absolute roll | 45.5° | 49.2° | 178.0° |
| Steering ramp | Maximum probe/body residual | 35.9 cm | 92.4 cm | 1000.6 cm |
| Trick ramp | Maximum absolute pitch | 33.3° | 32.3° | 30.7° |

The wall metric observes rigid corners beyond its front face while within its
finite tangential extent; it does not establish every wall-sweep contract.
Platform intrusion is sampled only inside the tracker's horizontal bounds and
vertical slab. It can include source transient overlap: at 60 Hz, all three
policies reach about 22.45 cm in the sampled platform case. A smaller overlap is
not automatically evidence of more faithful gameplay.

Gradual draining stays broadly near the fresh control here, while continuous
carry changes support, reflections and trajectory substantially. On the steering
ramp, periodic phase zero reaches about 50.7° roll and 124.4 cm residual. On the
partial platform landing it produces 89 vertical sign reflections over three
seconds, versus fresh 20 and relaxed 23. More contact events are not necessarily
glitches, but these observations support avoiding abrupt reset boundaries.

Transporting the relaxed residual with the body's frame changes little in these
controls. At 120 Hz the steering ramp reaches 49.4° roll rather than 49.2°, with
100.9 cm rather than 92.4 cm residual. Neither interpretation establishes itself
as uniquely correct. World-space independent trajectories and body-attached
deformation have different meanings; do not impose transport merely because it
sounds geometrically tidy. A component test independently checks the transport
operation's quarter-turn and inverse, without translating the offset.

## Which geometry should drive angular response?

The preceding promising prototype carries collision-query geometry while its
free angular response still evaluates a rigid reference shape. That distinction
needs an explicit meaning before runtime use. It is not automatically an
implementation error: a collision trajectory and an arcade angular controller
can intentionally use different representations.

The new counterfactual instead computes free squared shortening from actual
carried start/free edges. Keep pre-existing strain geometric, and normalize only
its change during the update:

```
Q_reference = Q(start) + (Q(free) - Q(start)) / h
```

The contact calculation already uses this scalar normalization for its actual
geometry. The source curve, equal-rate guard, sign policy and strongest-pair
arbitration remain. When no residual is applied, the test hook retains the
original analytic rigid-reference path exactly. An independent pair test checks
the geometric/elapsed-time decomposition.

This is a **shape-history** model: retained compression now drives free rotation
as well as contact queries. Results at 120 Hz, versus the earlier **contact-history**
interpretation of relaxation:

| Saved whole fall | Contact history | Shape history |
| --- | --- | --- |
| 75 cm: final initial reflection after first contact | 158 ms | 125 ms |
| 75 cm: centroid rise | 205 cm | 316 cm |
| 75 cm: first-100-ms roll / pitch travel | 3.8° / 62.0° | 38.7° / 85.8° |
| 20 m: final initial reflection after first contact | 83 ms | 83 ms |
| 20 m: centroid rise | 656 cm | 627 cm |
| 20 m: first-100-ms roll / pitch travel | 12.3° / 75.2° | 9.6° / 76.4° |

Both retain one rise in these saved cases at all four rates. The 721-case 120 Hz
grid changes from 12 multiple-rise cases under contact history to zero under
shape history. Both have zero existing motion alarms, and every channel gets an
initial reflection. **Zero is not a correctness target:** 44 cases in the
independent native Java fixture have multiple rises. Merging all sampled rises
may remove legitimate emergent behavior. Shape history also changes ramp
rotation: the steering control's maximum roll/pitch changes from 49.2°/33.6°
to 42.4°/39.4°. Thus "use the same shape everywhere" is a substantive model
choice, not a free consistency fix to promote automatically.

## Rotation and channel reconciliation alternatives

The existing [pair-transfer audit](pair-rotation-transfer.md), component-mode
split, motion-model qualification and stretch experiments already establish
that Java's compression angle is not the geometric angle fitting probe travel.
A rigid fit cannot represent the diagonal warp. More geometric rotation can help
pending progress while changing unsupported flight, takeoff and landing handling.
No new broad angular replacement is justified by the boundary sweep alone.

A new isolated test examines writing actual reconstructed corner travel back
into wheel channels. With channels `[109, -90, -90, -90]`, the pending channel is
descending while the reconstructed corner rises under the existing weak angular
response. Reconciliation would turn that pending channel upward **without any
contact**, at both authored and fine durations. Shared translation is preserved,
but the independent rebound channel is not. This could remove a later kick by
removing the pending impact, rather than preserving it with better timing.
It is a different channel/impulse model and needs its own rationale; it is not
an innocuous velocity-precision correction.

## Rigid-body impulse fallback

A conventional impulse model couples shared linear velocity and angular velocity
through mass and inertia. Even a single plane impact needs an effective contact
mass involving the contact lever arm and inverse inertia. Four sequential
contacts then need a simultaneous constraint interpretation or an iterative
solver. The original four independently reflected channels and compression
controller do not uniquely specify those quantities or that solve.

This could eliminate this particular probe/rebuild mismatch by replacing its
state model. It would also redefine independent wheel rebound, collision
coupling and some stunts. It remains a larger gameplay redesign, rather than the
next small tick-rate adaptation. No second production physics engine or new
dependency was added for this fallback.

## Replay and remaining integration requirements

An active steering-ramp replay test saves the simulation and the scoped research
history, advances, then restores. Restoring only the simulation produces
different snapshots; restoring both reproduces the entire continuation exactly.
The research checkpoint also copies diagnostic logs for convenience. A runtime
snapshot would store only evolution state, per car, and include it in hashes.
This test is not an end-to-end GGRS qualification of an unreleased candidate.

Production integration still needs explicit decisions about query trajectory
versus shape history, prior geometry for wall sidedness/sweeps, and clearing or
transporting state through repairs, teleports and support-offset changes. The
wall pass currently captures rigid previous geometry before the test offset is
applied. The sampled zero wall penetration does not prove that this combination
is correct for all carried-query trajectories. Multi-car collisions also need
qualification. No reset rule for these events has been invented to mask them.

The narrow leading candidate remains gradual **contact-history** draining. The
boundary evidence is encouraging, but it is still an intentional retained-state
model, not proof of a missing time multiplier. Keep shape-history rotation as a
diagnostic comparison given the large change in the small landing's roll.
Do not select it solely for merging more rebounds or matching one height.

## Reproduction and validation

```sh
cargo test -p nfm-sim --all-features --lib history_boundaries -- --include-ignored
cargo test -p nfm-sim --all-features --lib probe_transport
cargo test -p nfm-sim --all-features --lib carried_probe_shortening
cargo test -p nfm-sim --all-features --lib reconciling_channels_to_rigid
cargo test -p nfm-sim --all-features --lib report_probe_history_angle -- --ignored
cargo test -p nfm-sim --all-features
cargo clippy -p nfm-sim --all-targets --all-features -- -D warnings
```

Reports write `nfm-probe-history-{boundaries,body-boundaries,angle-boundaries}.csv`,
`nfm-probe-history-angle-landings.csv` and `nfm-probe-grid-angle.csv` under the
temporary directory. All 660 active unit and 36 integration tests pass; 170
tests remain ignored by default. The boundary, angle-landing and angle-grid
reports were explicitly executed. Strict simulation Clippy and formatting pass.
