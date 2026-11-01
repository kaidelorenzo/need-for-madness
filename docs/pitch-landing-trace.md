# Saved 60-degree pitch landing: contact timing and reconstruction

This investigation leaves runtime physics unchanged (model v86, protocol 129).
It explains where the saved 120 Hz rebound loses upward momentum relative to
Java. It does not declare every cross-rate difference a bug or prescribe a bounce
height to tune toward.

## Establish the source comparison first

The prepared state is the original Tornado Shark drop, just before first contact:
pitch 60 degrees, equal downward wheel channels, neutral controls. The source
simulation matches the next 24 original Java states: body position, physical and
visual angles, contact state and wheel velocities. Numeric equality treats signed
zero as the same motion; this is not a cross-platform hash qualification.

The source completes the saved rebound with 158.27 cm clearance. Current default
21 Hz reports 184.01 cm and 120 Hz reports 110.23 cm. The configured runs include
experimental adaptations and qualified source repairs, so the 21 Hz/default
path is not an assertion of exact Java parity.

## Where the upward momentum changes

Values below use Y-down centimetres per authored update. Pair intervals are
elapsed time between first rear and first front reflection.

| Observation | Original Java/source | Default 21 Hz | Default 120 Hz |
| --- | ---: | ---: | ---: |
| Rear pair incoming | 129.000 | 128.918 | 124.421 |
| Rear pair outgoing | -63.039 | -62.999 | -60.802 |
| Pair impact interval | 48.182 ms | 47.619 ms | 91.667 ms |
| Front pair pitch at impact | 10.000 degrees | 11.148 degrees | 3.081 degrees |
| Front pair incoming | 136.000 | 135.836 | 137.739 |
| Front pair outgoing | -35.072 | -35.921 | -30.016 |
| Rear velocity when front hits | -56.039 | -56.081 | -47.484 |
| Mean upward velocity after both pairs | 45.556 | 46.001 | 38.750 |
| Physical probe centre Y after front impact | 220.654 cm | 208.932 cm | 239.546 cm |

The first rear reflection is close. The larger deficit opens before the front
pair lands. Two existing source operations account for the later momentum:

```
rear velocity at front impact = first rear outgoing + 7 * elapsed authored time
front outgoing = -front incoming * (bounce - 1 + abs(sin(pitch))/3)
```

The saved case has no roll, and neither source multiplier bound activates.
The actual simulation matches these equations. A regression checks the configured
21/120 Hz contact events rather than pinning their end heights.

Relative to Java, the 120 Hz rear pair has 8.56 fewer units of upward speed when
the front hits. The front pair has 5.06 fewer units, mostly from the smaller tilt
bonus. Their mean deficit is 6.81. There is no additional restitution attenuation
or unexplained impulse loss in this interval. The 120 Hz centre is also about
18.9 cm lower at that point than Java's. Thus free flight begins from a different
position as well as with less upward speed; final clearance also depends on the
coarse integrator, reconstruction and orientation. This does not establish that
every later landing/collision operation is correct.

## Why the front pair arrives later

Finer updates first detect the rear contact much earlier within the motion that
Java groups into one update. Java advances both pairs farther before reflecting
the rear pair. Its first partial contact therefore has deeper overlap and a much
larger compression turn. This is ordinary coarse event sampling, not by itself
an incorrect Rust branch.

The subsequent weak-response/reconstruction phase is important too. Java's
compression-to-rotation operator uses wheel-pair shortening, not a rigid body's
angular velocity. If the predicted pair stretches beyond its rest length, the
operator can return its one-degree fallback despite a large differential wheel
velocity. Reconstructing the rigid car then removes the predicted deformation.

A small airborne component case, with no contact, isolates this operation:

- Initial pitch 3 degrees; front channel 135, rear channel -50.
- At 120 Hz, the free probes predict the front below the rear: relative Y -21.43 cm.
- The weak angular update leaves physical pitch at 2.827 degrees.
- Reconstructed relative Y is +9.96 cm: a 31.39 cm relative correction.
- The common centroid and velocity channels are unchanged.

This is a temporary-probe correction, not a 31 cm car teleport. In the actual
saved 120 Hz landing, four weak-response rebuilds occur before the front impact;
the corresponding 21 Hz interval contains none. They repeatedly reset relative
probe geometry while the car centre continues moving. The source-sized component
has the same mechanism, with a larger per-evaluation residual.

`free_rotation.csv` adds 60 independent one-update Java cases across pitch/roll,
angles and relative wheel rates. The weak response exists in original Java; it
is not evidence that the Rust port accidentally invented it. Changing it needs
a purposeful timestep adaptation and a check of the intended post-bounce feel.

## Counterfactuals that were not retained

The trace also exposes a timestep-sensitive free response: at one frozen state,
the source-sized curve gives about 52.60 degrees per authored update, while
normalized short-step strain saturates at 90. That observation alone does not
choose a uniquely correct nonlinear continuation.

Disposable experiments tested three possibilities:

- Evaluating a complete authored-unit free response as a rate ignored actual
  short-step compression after the virtual edge passed its minimum. It produced
  a long one-axle interval; it changes the operator's interpretation, rather than
  simply fixing a multiplication.
- Applying a square-root clock outside the free angle reduced the sampled turn
  from 15.57 to 11.90 degrees, but clearance changed only 110.23 to 110.53 cm.
  That continuation also changes the angle curve's effective rate bound; the
  trace alone does not establish it as a better general operator.
- Treating the contact contribution as unscaled changed the first contact turn
  substantially, but front-impact timing stayed the same and clearance became
  110.15 cm. It also lacks qualification for continuing pressure contacts.

None resolves the identified coupling. Their runtime changes were removed, and
no coefficient, threshold, source rule or physics option was added for them.
The existing experimental contact-skin fix remains intact.

## Next component to adapt

Investigate weak rotation and rigid reconstruction together: how should relative
wheel travel influence the next contact while preserving the source's quiet
post-bounce rotation? A global angular-speed floor or stronger restitution would
change additional behaviors without resolving that question. Keep fully airborne
post-rebound controls alongside partial-contact cases; preserving every virtual
shear displacement is not automatically a requirement of this arcade model.

The distinction is now concrete: this saved height difference is governed by
contact progression and the source compression/rebuild coupling, rather than an
unidentified bounce-strength factor. A successful change should explain that
local operation before using the full rebound as an observation.

## Reproduce

```
cargo test -p nfm-sim --lib free_rotation_tests -- --nocapture
cargo test -p nfm-sim --lib pitch_trace -- --include-ignored --nocapture
cargo run -p nfm-tools -- oracle
```

The pitch report writes `/tmp/nfm-pitch60-contact-phases.csv`. CSV timestamps mark
step starts; printed impact times mark step ends relative to the prepared state.
Full phase rows remain in the file; terminal output is limited to impacts,
selected angular decomposition and complete-bounce summaries.


## Equal-state interval follow-up

The weak-response residual above identifies a mechanism, not a new defect by
itself. A separate free-flight test now freezes a pair immediately after the
rear rebound: pitch 53.376774 degrees, front/rear channel difference -185.22302.
The mean channel does not affect this pair response. It advances one authored
interval using one, two, six, twelve, 48 or 192 equal subdivisions, rebuilding
ordinary temporary probes after each movement pass. Pitch and roll are tested;
there is no floor, damping override or persistent probe geometry.

For pitch, the single experimental authored-duration update turns 52.594 degrees;
six subdivisions turn 49.701 degrees; 192 turn 51.453 degrees. These are evolved
states, not repeated evaluations of the same frozen formula. The six-way split
is approximately the 120 Hz regime, not an exact 120 Hz tick. This case does not
show an unexplained large rotation loss. Near level, subdivision changes which
steps encounter shortening and which use the weak response. For example, a
3-degree start ends at 2 degrees after one or six subdivisions, and about
-0.55 degrees after 192. That difference alone does not prove a gameplay defect.

An active component test covers both axes, six starting angles and five
subdivisions (60 intervals). It verifies the analytic ballistic centroid,
gravity-only changes to all four wheel channels and the authored response's
angular-rate bound. It deliberately does not demand equal final angles or exact
composition of the nonlinear compression operation. A weak turn per authored
interval, rather than per simulation tick, already preserves the intended clock.

### Separate contact history from the free response

The original impact intervals need an explicit time origin:

| First reflections, measured from the prepared pre-contact state | Rear | Front |
| --- | ---: | ---: |
| Java/source | 48.182 ms | 96.364 ms |
| Default 21 Hz | 47.619 ms | 95.238 ms |
| Default 120 Hz | 16.667 ms | 108.333 ms |

Thus the 120 Hz front impact is about **12 ms later than Java in absolute time**,
not 44 ms later. The 44 ms difference in rear-to-front interval also includes
the earlier rear reflection. Gravity acts on the reflected rear channels during
that extra time. Java integrates farther before observing its first impact;
its larger first-step penetration and compression create a different release
state. The comparison cannot assign that history to free rotation alone.

A second report freezes the *entire actual snapshot* just after the first rear
reflection, then resumes that identical state at each rate. No fields are
adjusted to manufacture a release angle or height.

| Release snapshot | Rate | Time until front reflection | Pitch at start of impact step |
| --- | ---: | ---: | ---: |
| Default 21 Hz rear release | 21 Hz | 47.619 ms | 11.148 degrees |
| Same snapshot | 120 Hz | 41.667 ms | 3.698 degrees |
| Same snapshot | 240 Hz | 45.833 ms | 1.848 degrees |
| Default 120 Hz rear release | 21 Hz | 95.238 ms | 0.819 degrees |
| Same snapshot | 120 Hz | 91.667 ms | 3.081 degrees |
| Same snapshot | 240 Hz | 91.667 ms | 1.389 degrees |

These narrower timings differ by at most about 6 ms. They do not establish
exact rate independence, but show that the earlier 44 ms interval difference
cannot be explained as a free-rotation clock error. The reported pitch is the
pose used by the source-shaped contact pass before the current step's alignment;
finer updates can change it before a contact that Java handles in one update.
Do not impose equality of these discrete samples as a new contract.

### Diagnostic intervention and decision

A disposable run removed the experimental weak angular minimum. The 120 Hz
front impact remained at 108.333 ms; its incoming pitch changed from 3.081 to
3.773 degrees and mean outgoing upward speed changed from 38.750 to 39.027.
Full clearance rose from 110.23 to 118.02 cm, which also includes later
orientation changes. This does not justify discarding Java's intentional weak
response: it is not a correction to a misplaced time multiplier. The runtime
edit was restored.

No additional solver change is warranted from these component results alone.
The smaller bounce remains a measured difference, not automatically a glitch.
The next useful comparison, if playtesting still identifies a problem, is
first-contact phase and release-state sensitivity across several drops. Avoid
forcing the coarse contact history into finer ticks or adding angular speed to
recover one final height. Model v86 and protocol 129 remain unchanged.

Additional reports:

```
cargo test -p nfm-sim --lib report_free_rotation_over_equal_elapsed_intervals -- --ignored --nocapture
cargo test -p nfm-sim --lib report_matched_rear_release_states -- --ignored --nocapture
```
