# Physics and racer AI review — 2026-10-21

Historical investigation: measurements and proposed next steps belong to the
revisions recorded below. Use the [current testing and playtesting workflow](physics-testing.md)
to decide what to investigate; cross-rate agreement is not an acceptance target.

Reviewed production baseline: `b631226`, network protocol 43. This investigation
changes no physics, AI presets, gameplay thresholds, or recorded trajectories.
Java's multiplayer behavior remains the reference; a matching landing distance
is insufficient justification for a different contact rule.

## Verification and reproduction

The pinned Java checkout is
[`f0874f9`](https://github.com/catb0t/need-for-madness-source/tree/f0874f99c6630085da1d57a51874f68a712a8908).
All **35 Java fixture groups** regenerate and compare successfully. All 17 existing
content/loading tests pass, including stage-26 AI completion at 30/120 Hz.

```sh
cargo run --offline -p nfm-tools -- oracle
cargo test --offline -p nfm-content --test loading
cargo test --offline -p nfm-sim --all-features --lib -- --ignored --nocapture --test-threads=1
cargo test --offline -p nfm-content --test ai_diagnostics report_racer_decisions -- --ignored --nocapture
cargo test --offline -p nfm-content --test ai_diagnostics report_route_stalls -- --ignored --nocapture
```

The ignored physics suite runs four reports and the outstanding rough-road
qualification: **four pass and rough-road qualification fails**. The reports print
measurements, not acceptance assertions. Source fixtures establish fidelity of
the source-step path, not configured-rate equivalence or mixed-platform determinism.

The oracle needs Java and a Java compiler. If this environment supplies the
`jdk.compiler` module without a `javac` executable, a local launcher invoking
`java -m jdk.compiler/com.sun.tools.javac.Main` suffices; no source changes are needed.

## Physics findings

The subsequent [rough-road investigation](rough-road-feedback.md) traces the
contact/grip feedback. Its reset exclusion improves scalar speed without fixing
actual travel; use those newer causal results alongside this baseline survey.

### Rough-road behavior remains meaningfully rate-dependent

The existing ensemble uses Tornado handling, eight seeds, five seconds of held
acceleration, and flat rough trackers **without generated rough-road triangles**.
Thus the added support mesh cannot be the sole explanation.

| Roughness | Rate | RMS chassis height (cm) | Peak mean upward wheel speed | Mean scalar driving speed |
| --- | ---: | ---: | ---: | ---: |
| 3 | 20 | 29.344 | 48.088 | 195.247 |
| 3 | 120 | 9.168 | 45.474 | 120.553 |
| 4 | 20 | 68.749 | 63.564 | 184.257 |
| 4 | 120 | 16.514 | 39.107 | 100.720 |

Speeds use authored units per source update. Scalar speed drops about 38% and
45% between these rates. These are coupled driving/ride measurements, not an
isolated proof that kick strength is wrong. Height is non-monotonic with rate:
grade-3 RMS returns to 29.145 cm at 240 Hz while speed remains 123.138.

[Java's rough-road block](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836)
assigns whole upward velocities to randomly selected wheels. Our authored-cadence
bursts preserve those correlated assignments. Further scaling their strength by
`dt` would change the event's meaning. The current contact skin, wheel
reconstruction, support transitions and speed reconciliation still interact with
those events at the configured tick rate. Isolate these interactions before
changing a kick or adding another exception.

### The ramp discrepancy is sensitive to contact timing

The existing stage-26 report starts Tornado at full speed with a 200-source-update
power reserve, changes its starting z by 0/70/140 cm, and applies the same
position-triggered trick input. Each clock samples takeoff/landing on its own
ticks. The table shows total forward travel from the approach start.

| Start offset (cm) | Travel at 20 Hz (m) | Travel at 120 Hz (m) | Pre-takeoff reconciliation candidates, 20 / 120 |
| --- | ---: | ---: | ---: |
| 0 | 314.98 | 241.49 | 0 / 3 |
| 70 | 279.76 | 312.09 | 1 / 2 |
| 140 | 307.66 | 239.19 | 0 / 3 |

The sign of the travel difference changes with the starting offset. A multiplier
chosen from one jump would be unreliable. These are real sensitivity measurements,
not precise equal-time comparisons; the shorter contact reports remain necessary.
The reconciliation counter observes `mtouch && skid == 2`, rather than logging
the exact amount of speed changed by each event.

Java builds the pitched wheel target at
[Mad.java:722](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L722)
and later reconstructs scalar speed from horizontal wheel motion at
[Mad.java:854](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854).
That is an intentional discrete source rule. More frequent partial/full support
transitions can invoke it more often. Suppressing the trigger, compensating speed
by slope angle, or restoring power afterward would change that rule without
explaining the timestep effect. Keep it while investigating the contact sequence.

### Combined-angle landing differences are not solely a high-rate problem

`combined_ground_response_exposes_remaining_java_difference` records a 40-degree
roll / 20-degree pitch drop. Source-step peak upward speed is 65.258 authored
velocity units and rebound is 151 cm; configured execution at essentially the
same interval gives 56.121 units and 109.967 cm. The configured paths immediately above and below scale 1 agree with each
other, but differ from the integral source path. Their upward speeds use authored
units; rebound is a position difference.

The configured solver intentionally retains fractional coordinates, target
velocities and several derived angles, while source execution narrows at Java
call sites. This makes different contact histories possible even near the source
interval. The test records the discrepancy; it does not qualify it as acceptable.
It warrants tracing the **first divergent contact branch**, not a landing-specific
bounce multiplier. Retaining fractional accumulated motion is necessary at high
rates; retaining fractions in every derived source expression is a separate choice.

### Existing model differences still need explicit justification

- Added rough-road support triangles and their extra support projection are absent
  from Java. Review visual intersection and ride behavior together before keeping
  both mesh support and authored kicks. Removing triangles alone cannot resolve
  the flat-tracker result above.
- Configured wall response affects the whole chassis, separates motor pressure
  from incoming momentum, and blends subsequent wall speed reconciliation by
  timestep. These are adapters with focused coverage, not literal Java branches.
  Grazing and combined-corner cases remain worth qualifying independently.
- Compression-derived chassis rotation now applies directly; only Java's fixed
  one-degree fallback scales with time. The previous geometric replacement and
  blanket angular scaling are historical experiments, not current policy.

See [the audit](physics-audit.md), [contact review](physics-contacts.md), and
[local contact experiments](ramp-local-response.md) for the implementation map.

## AI findings

### Method

[The complete matrix](measurements/ai-racers-2026-10-21.csv) contains 96 real
simulation runs: stages 1/3/17/26, rates 21/120, seeds 0/1/2, solo Tornado versus
six-car packs, and normal tricks versus no **new** tricks. Both variants retain
the same landing controller. Runs last 90 simulated seconds with a 15-lap limit;
the inactive human is moved off the starting grid. The six bots use catalog
models 1–6, with the human in model 0. All bots use the racer preset, not the
menu's mixed racer/aggressor lineup. No replay or rendering is included here.

First-lap non-completion counts as 90 seconds in the bounded mean, including
wasted cars. Power/speed/controller fractions are sampled while the bot remains
active. A stunt-controller selection can mean landing recovery, so that column
must not be interpreted as a count of tricks actually performed.

### Higher power alone is not a sufficient racing objective

Solo Tornado results are means over the three seeds, with power averaged over
90 seconds. First laps and later mean power cover different intervals.

| Stage | Hz | First lap with tricks (s) | Without new tricks (s) | Mean power with / without |
| --- | ---: | ---: | ---: | ---: |
| 1 | 21 | 20.71 | 21.14 | 68.8 / 44.7 |
| 1 | 120 | 20.45 | 17.36 | 70.3 / 48.2 |
| 3 | 21 | 43.62 | 45.38 | 71.9 / 49.9 |
| 3 | 120 | 38.73 | 36.88 | 67.2 / 55.8 |
| 17 | 21 | 45.57 | 39.86 | 68.1 / 61.1 |
| 17 | 120 | 32.26 | 42.33 | 80.2 / 56.2 |

Tricks genuinely earn useful power; disabling them globally is not the answer.
But current selection/landing can cost more time than the power returns. This
ablation changes the whole subsequent trajectory, not just the trick animation;
it does not by itself identify whether a slow case came from line, rotation,
landing or later interactions.

At 120 Hz, the six-racer packs with tricks complete a first lap in 12/18 car
entries on stage 1 and 6/18 on stage 17, with 6 and 9 wasted respectively. Without
new tricks these become 15/18 and 7/18, with 3 and 6 wasted. At 21 Hz, tricks help
the corresponding first-lap counts: 17/18 versus 15/18, and 17/18 versus 9/18.
Contact and survival matter independently of requested throttle or cruising speed.
These figures do not justify cautious general car avoidance: ordinary contact is
part of the desired game. Inspect landing direction and oncoming dodges in packs.

### Stage 26 needs a longer race window

No racer in this matrix completes stage 26 within 90 seconds. That alone is not
a route-stall finding: the stage has 14 required gates. The solo trace continues
advancing, reaching gate index 8 at 21 Hz and 7 at 120 Hz after 120 seconds.
Stage-17 solo traces also continue around the circuit. The existing stage-26
600-second completion regression passes at 30/120 Hz for its configured default
profile. Do not confuse that basic-profile check with the advanced-racer matrix,
or treat a generous completion bound as competitive-pace qualification.

### Useful Java capabilities to retain in a cleaner design

| Capability | Java behavior | Current Rust gap / appropriate direction |
| --- | --- | --- |
| Contact-aware control handoff | [Control.java:1187](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1187) distinguishes `mtouch` from `wtouch` via `usebounce`. Landing has its own contact progression. | Perception merges both flags into `grounded`; stunt memory resets on either. Preserve both observations for AI and test brief partial contacts before choosing a handoff policy. This does not require changing physics support flags. |
| Ramp opportunities | [Control.java:1233](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1233) uses authored route kinds and `rampp` to seek/skip ramps according to power and behavior. | Rust follows its route and decides after becoming airborne. Add route-aware jump opportunities, constrained by required gates and available road, rather than merely raising trick frequency. |
| Flight/landing phases | [Control.java:1984](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1984) begins tricks from motion/height, then [switches to landing](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L2171) and corrects coupled axes. | Rust has these phases, but airtime assumes a flat landing plane. Its clearance scan only recognizes horizontal trackers. Add a bounded read-only query of actual track surfaces ahead, then select a maneuver with a useful landing corridor. Do not add a second physics solver. |
| Repair approaches | [Control.java:1780](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1780) follows approach points before the ring. | Rust targets the ring directly with a height filter. Give repair goals an approach path using retained auxiliary route points. |
| Difficulty and personality | Java mixes aim, braking/handbrake choices, ramp preference, deliberate hesitation and stage/car branches. | Keep configurable skills and optional authored route hints. Do not copy deliberate slowdowns or stage-number conditionals into the general expert racer. |

Current steering already includes bend lookahead, checkpoint-safe reacquisition,
and slip countersteering. Additional generic steering policies are not automatically
an improvement. Its final steering is a binary decision about heading toward one
point; it lacks an explicit desired landing heading or a committed trajectory
through a jump. Improve the intent those existing controls receive first.

## Recommended order of work

1. **Improve AI observation before adding more rules.** Preserve separate support
   flags and add a small, bounded track-surface query. Test inclined/elevated
   surfaces and short partial contacts. All observations remain derived; behavior
   memory remains ordinary rollback state.
2. **Make trick plans include their exit.** Choose a useful ramp/landing corridor,
   fit a maneuver to estimated flight time, and hand back to driving deliberately.
   Evaluate power, gate progress, damage and time together. Keep the full-throttle,
   contact-friendly racing policy.
3. **Trace the earliest physics discrepancy.** Start with the short combined-angle
   drop, then one rough-road burst under equal initial speed. Record projection,
   support flags, wheel motion, selected compression and speed reconciliation at
   common times. Separate derived integer narrowing from accumulated motion.
4. **Change only a demonstrated mechanism.** Put any justified timestep conversion
   in the existing adapter, beside a pinned Java reference. Retain event responses
   unless evidence establishes a rate law. Check multiple phases, rates and cars,
   including 21 and non-multiple rates such as 59/144.
5. **Use broader races to judge the change.** Solo runs expose navigation/control;
   packs expose collisions and survival. A better final jump distance does not
   excuse worse intermediate response, and a local discrepancy need not be fixed
   if playtesting shows no meaningful handling problem.

This keeps the source-shaped physics boundary and existing AI architecture. It
adds neither track-specific physics multipliers, post-jump speed restoration,
extra movement loops, nor a dependency on reproducing an exact Java race endpoint.
