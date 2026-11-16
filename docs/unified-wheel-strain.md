# A shared wheel-pair strain response (v107)

The [minimal stretch retest](minimal-stretch-retest.md) compares this response
with two general negative-compression rules that omit the geometric policy.
They preserve the saved last-wheel improvement but still show excess rotation.


The [subsequent phase attribution](rebound-phase-attribution.md) separates useful
contact-closing rotation from changed approach and later free-flight motion.

The earlier negative-compression experiment was a hybrid. Compression converted
squared shortening into an authored angular response; stretch directly followed
transverse travel. This version gives the extra response a reciprocal-length
continuation of the compression curve and the same angular clock. The existing
free-motion and contact-projection calculations now provide an admissibility
limit, rather than choosing the extra response strength on their own.

This remains the explicitly selected `compression_with_stretch` comparison. No
new setting is added. `compression` retains the previous source response and
its configured adaptations. Positive pair candidates are unchanged bit for bit
at the same state. Neither choice changes Java bug-fix ownership. Race agreement
is v107; wire protocol remains 146 because the packet/configuration schema is
unchanged.

## What was inconsistent

The [source curve](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274), before its velocity guard, direction, minimum and narrowing,
is:

```
q = 1 - length²/rest²
compression_angle(q) = asin(sqrt(clamp(q, 0, 1)))
```

At one authored update this is `acos(length/rest)` for compressed pairs. The
experimental extension measures an effective squared shortening on its existing
clock, evaluates that curve as an angular rate, then multiplies by elapsed
authored time `h`.

The previous stretch branch instead measured a tangent-projected part of the
actual free edge displacement, applied `atan2`, and used that **angle** directly.
That calculation already contains elapsed time. It was a reasonable kinematic
model in isolation, but it was not the same constitutive response as compression.
A pair could switch between two different strength calculations at `q=0`.

A component reproduction fixes the initial edge at `(200, 0, 0)` and the free
edge at `(200, 200, 0)`. Projection leaves a roughly 45-degree edge direction
while its length passes through the 200-unit rest span. The old optional branch
switches from the one-degree source minimum to about 35.26 degrees as the
projected strain changes from barely positive to barely negative. This is an
error in our optional model, not a newly claimed Java defect.

The new four-wheel chassis regression exercises the actual angular operator on
both sides of that boundary. A microscopic span change no longer produces that
large angular step; the unchanged source minimum owns the neighbourhood.

## The candidate law

Use the shorter-to-longer ratio for the geometric angle:

```
compression: acos(measured_length / rest_length)
stretch:     acos(rest_length / measured_length)
```

Expressed in the same effective squared-shortening variable as the existing
compression response:

```
Phi(q >= 0) = asin(sqrt(clamp(q, 0, 1)))
Phi(q < 0)  = atan(sqrt(-q))
```

The second identity follows from `r² = 1-q` and
`acos(1/r) = atan(sqrt(r²-1))` for `r > 1`.
Exchanging measured and rest lengths preserves the magnitude: a half-length
compressed pair and a double-length stretched pair both give 60 degrees before
timestep integration and contact limits. Both sides approach `sqrt(|q|)` at
zero. They are continuous there, but their derivatives are not finite. The
source minimum remains a separate, unchanged rule.

This is a defensible **constitutive choice**, not a unique real-valued analytic
continuation specified by Java. Java does not define this negative branch.
There is no fitted gain, angle ceiling, speed threshold, landing-pattern gate or
car/track-specific coefficient.

## Keep response and constraints separate

1. Calculate the existing compression candidate and effective scalar `q`.
2. Preserve nonnegative compression exactly.
3. For negative `q`, calculate `h * Phi(q)` as the candidate magnitude.
4. Bound the extra turn by transverse free travel that survives contact
   projection, using the already-qualified geometry calculation.
5. Keep the source candidate if the bounded extra turn is not stronger.

The source equality guard, existing direction policies and strongest-pair
selection are retained. Contact may remove free stretch motion but cannot create
it or amplify it. Pure axial stretching still cannot manufacture extra rotation.
This is why a common scalar curve alone is insufficient: length does not tell
whether a free edge changed direction or merely stretched along its own axis.

An unconstrained prototype used the shared scalar directly for the final
projected pair. It failed the projection-only no-extra-motion regression and
several actual ramp/contact checks. Retaining the geometric limit preserves that
operator boundary. This is a constraint derived from actual motion, not a tuned
maximum angle.

The geometric limit receives **no second time multiplier**: it already measures
actual travel. The constitutive response uses the same authored clock as
compression. The previous actual-travel test remains, now explicitly exercising
the geometric limit. A separate runtime test holds effective free strain rate
constant across durations and checks that the constitutive turn scales with `h`.
It does not hardcode a duplicate of the implementation's angle formula.

## What is unchanged

Temporary probes still receive free travel and the ordered contact pass. Wheel
restitution, impacts, damage, stored channels, rigid reconstruction, floor/wall
repair and body following retain their previous implementations. There is no
new persistent geometry or simulation state. Native comparison fixtures keep
the compression setting and their original source path. Earlier positive-strain
bit-identity, projection-only, direction, recovery and rollback contracts remain
active.

## Limits of the result

The shared curve does **not** resolve the reported dirt-ramp rollover by itself.
In the straight dirt-ramp controls, the geometry bound still allows substantial
rotation and can determine the result before the new strain strength binds.
The known-failure diagonal-warp and dirt-ramp goals remain unresolved; they are
not waived or weakened.

Sharing a curve and clock also does not prove whole-trajectory equality between
rates. The existing effective scalar still contains timestep dependence. For a
frozen flat pair with fixed relative virtual channel `u` and span `L`:

```
q_effective = -u²*h/L²
unbounded strain turn = h * atan(|u|*sqrt(h)/L)
```

Thus that isolated signal has an `h^(3/2)` leading term before the original weak
minimum and geometric bound. This is a strain-response model, not a claim that
the virtual channels directly prescribe rigid-body angular velocity. The source
compression response already makes that distinction. A frozen geometric-angle
contract must not be mistaken for an independent requirement on this different
constitutive model. The scalar's sampling/normalization remains a separate
question for future rate qualification; no compensating exponent is introduced.

A temporary fixed-authored-free-prediction experiment also changed the positive
clock and lost the saved complete rebound observations. It is not included.
The current change preserves the existing scalar sampling on both sides and
isolates the response-law change.

## Reproduction

```sh
cargo test -p nfm-sim --all-features --lib wheel_rotation
cargo test -p nfm-sim --all-features
cargo test -p nfm-sim --all-features --lib report_stretch -- --ignored --nocapture --test-threads=1
cargo test -p nfm-sim --all-features --lib report_mixed_pair_turn_candidate -- --ignored
```

New component contracts cover reciprocal-length symmetry, exact positive-source
identity, the two-sided small-strain limit, a shared clock at fixed strain rate,
projection across zero strain, geometric permission/source-floor bounds, and the
actual four-wheel angular discontinuity. Full simulation/replay and real-content
checks qualify the resulting paths separately; they are not used to fit the
curve.

## Qualification and open regressions

| Check | Result |
| --- | --- |
| All-feature simulation unit tests | 624 pass |
| Simulation integration tests, including source/reference and rollback checks | 36 pass |
| Real-content AI navigation | 8 pass |
| Real-content landing matrix | 8 pass |
| Real-content landing sweep | 13 pass |
| Real-content AI diagnostics | 38 pass, 3 fail; unchanged v106 baseline has 41 pass |
| Strict simulation/content Clippy and formatting | Pass |

The three AI regressions are retained as active failures:

- `usable_on_route_jumps_keep_the_normal_racing_cases_above_eighty_percent`:
  the 21 Hz Garden Lead Oxide case spends 268 of 945 observed ticks below 80%.
- `failed_launches_can_build_power_and_repair_and_replay_exactly`:
  the low-power Nimi stage-3 case does not complete repair within 60 seconds
  at 21 Hz.
- `low_power_garden_repair_completes_its_obstacle_detour_and_replays`:
  the damaged Garden subject does not complete repair within 40 seconds
  at 21 Hz.

These are observed regressions of the new comparison model, not pre-existing
failures. The tests were not weakened or ignored, and the physics curve was not
calibrated against those seeded AI outcomes. They require separate trajectory
and controller investigation. This is not an all-green project qualification or
an assertion that the new model's handling is fully resolved.

The two saved 120 Hz delayed-rebound controls still have one initial rise.
The 75 cm case finishes its initial reflections about 142 ms after first contact
and records 2.97 m of centroid rise; the 20 m case finishes after about 108 ms
and records 7.30 m. The preceding model observed 125 ms / 3.21 m and
92 ms / 7.99 m. These are descriptive observations, not fitted acceptance targets.
Straight dirt-ramp entries still overturn with the comparison setting at both
21 and 120 Hz. Set `[race] wheel_rotation = "compression"` to compare with the
previous source compression response.
