# Rebound rotation fed back through collision prediction

This follows the [continuing-support correction](continuing-contact-support.md).
The later [contact-response boundary correction](contact-response-boundaries.md)
extends velocity retention to geometric contacts that apply no velocity response.
The measurements below describe the earlier checkpoint.
It addresses a concrete playtest report: a tilted car appears to turn flat at
touchdown and continues turning after bouncing clear of the surface.

## Reproduction and cause

Use Tornado Shark, roll 15°, pitch 0°, downward wheel rate 220, initial support
gap 75 cm, neutral input, 120 Hz. The saved trace before this change shows:

| Tick | Physical roll | Contact |
| --- | ---: | --- |
| 2 | 13.47° | yes |
| 3 | 13.30° | no |
| 4 | 12.44° | no |
| 8 | 6.12° | no |
| 14 | 2.00° | no |

The contact-free turn accelerates from the authored weak response even though
no new input, contact or tyre force causes it. The collision predictor converts
independent wheel rates into a rigid trajectory. Its point displacement divided
by elapsed time gives coherent **incoming collision rates**, but this conversion
is not an identity on Java's virtual-wheel state.

Previously those derived rates replaced stored wheel rates on every airborne
update, even if the collision pass found nothing. The next update fed them back
through the nonlinear authored angular response. The resulting rotation was not
just the original contact impulse being integrated at finer resolution.

This is separate from Java's explicit near-level snap when four wheels contact.
That source rule can snap an angle within 10° to 0°/180°, but it does not explain
the saved contact-free sequence. That rule is unchanged here. The initial
staggered-wheel contact can still rotate the car; this fix does not establish
that every touchdown rotation now feels correct.

## Change

Keep the rigid collision trajectory and its coherent incoming rates. After the
contact pass, if there was no floor contact, no handled tracker and no tyre
support force, retain the original free-integration wheel rates. Prediction alone
must not rewrite the state driving the next authored angular calculation.

The existing contact-pass scratch state and source order are retained. Trace
`collision`/`projected` samples bracket the collision response before free-state
retention; `aligned` records the resulting angular/free state. Contacts and tyre
forces keep their actual response. No restitution factor, rotation cap, angle
threshold or new configuration setting is introduced. The ordinary source path
is unchanged; this remains under `experimental_scaling`.

## Evidence and limits

- The new actual-simulation test
  `a_banked_rebound_does_not_accelerate_its_weak_free_rotation` reproduces the
  faulty motion before the fix and passes at 60/120/240 Hz afterward, including
  exact snapshot replay. Before the fix the 60 Hz case turns 1.655° in 0.346
  authored updates where the source weak branch permits 0.346°.
- The existing free-rotation subdivision regression now passes without changing
  its expectation, as does the separating supported-corner regression.
- Saved unreachable-floor impulse, fresh downward crossing, rough recovery and
  supported settling regressions continue to pass.
- The full simulation suite reports 200 passed, 14 failed and 44 ignored,
  including the added regression. Assertions were not relaxed.
- The 20,208-row landing/ramp report still contains zero experimental motion
  alarms and zero nonfinite states. Ordinary-path rows are unchanged.
- The real-content neutral-slanted landing test now fails its requirement that
  its first rebound complete at 21 Hz. Its observed clearance is 39.7 cm and it
  ends upright and supported; the observer does not classify a completed cycle.
  That requirement combines all-four-corners-ever-upward with a later unsupported
  frame. It needs investigation alongside the physical trace; it is not removed
  or treated as proof that the rotation fix is wrong.

Saved combined roll40/pitch25, downward220, forward282, 120 Hz: clearance changes
from 736.5 to **721.7 cm**, and whole-rebound roll/pitch travel from 68.0°/53.0°
to **31.1°/30.3°**. The smaller downward80 case changes from 222.2 to **177.2 cm**,
still above the source's 82.9 cm. These are observations, not new acceptance
budgets. In particular, the reduced rotation needs playtesting rather than being
judged solely by agreement with Java's sampled endpoint.

Run:

```sh
cargo test -p nfm-sim --lib a_banked_rebound -- --nocapture
cargo test -p nfm-sim --lib partial_impact_free_rotation
cargo test -p nfm-sim --lib report_high_fall_rebound -- --ignored
cargo test -p nfm-content --test landing_matrix -- --include-ignored
```

Content fingerprint v47 / protocol 94 prevent mixing this physics with older
multiplayer builds.
