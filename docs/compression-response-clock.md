# Experimental compression-response clock

Historical derivation: the free-motion law below is superseded by the
[authored angular-rate split](authored-angular-rate.md). Its measurements describe
the earlier implementation, not current qualification.

This implements the continuous-response investigation following
[whole-bounce measurements](whole-bounce-rotation.md). Enable it with
`[race] experimental_scaling = true`. The ordinary/source path is unchanged.
There is no new setting, hidden update loop, persistent angular state or
restitution multiplier.

## Derivation

For a rigid pair with initial edge `e`, relative endpoint velocity `u`, rest
length `L`, and elapsed authored time `h`:

```text
q_free = |e + u h|² / L²
       = 1 + 2 (e·u)/L² h + |u|²/L² h²
```

Java converts the final length ratio into an angle using `acos(sqrt(q))`.
Near the rigid limit its angle is proportional to the square root of squared
shortening, not squared shortening itself. Merely executing that map more
often therefore does not give a consistent angular response over elapsed time.

The experiment measures the pair after free integration and again after
contact projection:

```text
free_shortening       = 1 - q_free
projection_shortening = q_free - q_corrected
response_shortening   = h * free_shortening + projection_shortening
angle                 = asin(sqrt(response_shortening))
```

`asin(sqrt(s))` equals `acos(sqrt(1-s))` on the compression domain and avoids
cancellation near zero shortening. Negative total shortening uses the source's
weak unequal-velocity slew; shortening above one represents zero remaining
separation. Bounding this geometric domain is not an angular-speed cap.

For pure free motion, write `free_shortening = A h - B h²`. The response is
`asin(h sqrt(A-Bh))`; its angle per authored time tends to `sqrt(A)` as the
step shrinks. This is a derived continuous-time limit. It retains the finite
endpoint-motion term rather than fitting an exponent to a landing endpoint.
The additional change introduced by projection remains a geometric event in
this first model. It can be negative when projection removes compression.

The source sign from the stored vertical velocities, exact equal-velocity
guard and strongest-pair/tie selection remain. The minimum unequal-velocity
slew is one degree per authored time unit. Experimental candidates retain
fractional angles; keeping Java's per-candidate integer narrowing and fixed
length-ratio threshold would reintroduce resolution dependence. At `h=1` the
squared-shortening expression recovers the source geometric angle, before its
integer narrowing. Ordinary source candidates keep their original threshold,
narrowing, fallback and complete event response.

Only angular-response inputs are converted. Actual wheel coordinates, integrated
velocities, ground projection, collision impulse coefficients and RNG order are
not rewritten by this clock. The conversion is shared by the original wheel
pairs across flight, ground, slopes and walls, as in the source calculation.
Contact/reconstruction interactions still need qualification.

## Local qualification

For a 45-degree bank with a five-unit relative wheel velocity, an actual
free-fall simulation from fixed geometry reports:

| Hz | Previous physical rotation rate | New rate |
| --- | ---: | ---: |
| 20 | 260 degrees/s | 276.06 degrees/s |
| 21 | 273 degrees/s | 276.00 degrees/s |
| 120 | 600 degrees/s | 276.84 degrees/s |
| 240 | 720 degrees/s | 277.12 degrees/s |

The finite endpoint term, float pose/trig resolution and ordinary integration
still introduce differences. The active test bounds the rate using independent
`asin` inequalities and the initial geometry/relative velocity, with a numerical
resolution allowance. It does not compare complete trajectories or fitted
bounce heights. A second actual-drop regression checks the first airborne
step after a real partial side impact at 60/120/144/240 Hz against the same
analytic envelope. Both regressions fail with the previous engine and pass with
the new clock. A separate check isolates geometric projection and the
zero-response guard for equal vertical velocities.

```sh
cargo test -p nfm-sim --all-features free_compression_uses_the_authored
cargo test -p nfm-sim --all-features the_first_airborne_step
cargo test -p nfm-sim --all-features experimental_clock
cargo test -p nfm-sim --all-features report_free_fall_pair_rotation -- --ignored --nocapture
```

For the shared 120 Hz side drop, the first two airborne corrections after
impact change from 43 and 29 degrees to approximately 16.71 and 15.60 degrees.
That is evidence about the local response clock, not proof that every landing
is now desirable.

## Iteration: separating contact was being recaptured

The first implementation exposed a previously passing mild side-landing
regression at 240 Hz. The trace showed a flat origin fixed at source y=206 for
many ticks while every wheel still had upward velocity (initially about -31
and -25 source units). The source five-unit reach repeatedly projected the
separating wheels back onto the floor. Full support then damped their rebound
away. A different rotation trajectory exposed this contact defect; weakening
or discarding the response clock would not address its cause.

The experimental horizontal eligibility rule now requires either actual
penetration or motion toward the surface when a probe lies within the
speculative five-unit reach. Separation is measured from actual free movement
of the probe, before contact/grip changes can obscure its direction. Actual
penetration still projects during outward motion. Approaching probes retain the
original reach, and its size is not scaled. The same rule handles the base floor
and elevated horizontal trackers. Sloped and wall eligibility are unchanged.

An actual outgoing-rebound regression fails in the old engine at 120 Hz and
passes across 20/21/59/60/120/144/240 Hz. The real-content mild side-landing
regression again passes at all seven rates. An existing experimental contact-
release regression also changes from failing to passing. No motion tolerance,
clearance requirement or trajectory expectation was weakened.

```sh
cargo test -p nfm-sim --all-features an_outgoing_rebound
cargo test -p nfm-sim --all-features experimental_contact_reach
cargo test -p nfm-content --test landing_sweep experimental_side_landing_keeps_rebound
```

## Whole-bounce observations and remaining work

After both changes, the shared side-drop peak clearances at 21/120/240 Hz are
approximately 301/185/170 cm; Java is about 299 cm. Rotation before the returning
contact is approximately 105/102/103 degrees, versus Java's 103 degrees. The
last initial wheel pair still contacts at about 39/7/4 degrees, versus Java's
38 degrees. The combined-angle case rises higher than Java. These remain
observations, not acceptance targets.

This model establishes a useful free-motion clock without pretending to solve
all landing behavior. Large-step endpoint re-expansion, contact sampling,
pose reconstruction/penetration, support damping and the angle-dependent
restitution feedback still interact. We should investigate their roles using
short scenarios and playtesting, rather than choose a multiplier based on the
final height. Treating projection as an event remains an explicit hypothesis;
temporary all-projection-scaled and free-only variants completed these whole-
bounce probes but did not provide a compelling reason to change that split.
They were removed rather than retained as extra options.

Source fixtures, the Java first-impact sweep, the complete source-bounce
regression and fixed-rate rollback remain separate qualification checks.
Content fingerprint v39 and wire protocol 85 reject mixed physics builds.

Validation on this revision: Java oracle regeneration/comparison, four source
integration checks, first-impact source grouping, complete source rebound,
post-impact restitution/rollback, protocol checks and Clippy pass. The simulation
library has 172 passing, 27 failing and 35 ignored tests; the existing experimental
contact-release failure is resolved and no new failing names appear. The
real-content landing sweep has seven passing, six failing and two ignored tests,
matching the earlier baseline failure names. The separating-contact regression
also covers an elevated horizontal surface at all seven configured rates.
The remaining failures are retained and are not a qualification of every car,
track, overlap or contact configuration.


## Follow-up: source phase explains the large remaining gap

The [contact-phase investigation](bounce-contact-phase.md) reproduces seven Java
rebounds with fixed incoming collision velocity and different impact phases.
It explains the outgoing velocity from the sampled angle and shows that the
single three-metre fixture is strongly phase-dependent. Step refinement of the
current model trends toward a lower bounce and reduces phase sensitivity. This
localizes the remaining difference without adding another physics multiplier.

The [contact-direction follow-up](contact-rotation-direction.md) fixes a separate
feedback loop in supported contacts. Contact-compression signs now follow the
projection geometry; free-motion signs and this response clock are unchanged.

The [slanted-landing phase trace](slanted-landing-step-trace.md) identifies a
large finite-step difference in this clock after a real partial impact. At high
relative wheel velocities, the endpoint re-expansion term changes which branch
coarse and fine updates take. Matching the gentle free-motion limit did not
qualify that regime; a contact-free same-state refinement now isolates it.
