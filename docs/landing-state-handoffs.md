# Late-corner rebound from an identical saved state

The combined-angle late contact is reproducible after removing differences in
initial impact grouping. It is a timestep-dependent consequence of temporary
probe rebuilding, rather than an identified omitted time multiplier. No runtime
physics change is made by this investigation.

## Isolated continuation

The neutral Tornado case starts with roll 20°, pitch 65°, mean descent 125,
front/rear spread 30 and minimum probe gap 75 cm. After two native authored
updates, the saved state has roll 10°, pitch 7° and origin height 92 cm. Its four
vertical channels are `[109, -56.59578, -90.20001, -90.20001]`; positive is down.
Three channels have already reflected, and their mean is upward.

The source-step snapshot and its next update match the independently generated
pinned Java fixture, including pose, origin, vertical channels and contact
latches. Modern continuations restore the complete same snapshot exactly, with
experimental scaling and Java fixes enabled in every run. Only timestep varies.
These are controlled continuations, not whole races started at different rates.

| Continuation | Remaining channel reflects after handoff |
| --- | ---: |
| Native source | 48.18 ms |
| Runtime 21 Hz | 47.62 ms |
| Runtime 60 Hz | 416.67 ms |
| Runtime 120 Hz | 441.67 ms |
| Runtime 240 Hz | 450.00 ms |

Additional saved states after the fine-step rear-pair contact, third-wheel
contact and near-flat pose show the same direction of timing difference. The
measurements are event observations at discrete update boundaries.

## Why it happens

Java integrates four temporary collision probes with separate stored velocities,
projects contacts and derives a new body pose. The next update reconstructs fresh
probes from that rigid pose. The temporary probe positions do not persist.

In the native continuation, the remaining corner begins about 66.9 cm above the
floor and travels far enough in one authored update to overshoot it by 49.1 cm.
It reflects in that update. At 120 Hz, the first free prediction moves only about
19 cm. There is no contact; rebuilding keeps the body centroid but discards part
of the corner's separate downward displacement. Its downward velocity survives,
while the other three upward channels lift the body. Eventually the remaining
probe reaches the contact band on the return.

This distinguishes a reconstructed reference anchor from the temporary collision
probe. Even Java can reflect a temporary probe and finish that update with the
rebuilt anchor above the floor. Treating those as persistent physical wheels
would change the source model and require a separate contact-model design.

The report records incoming, projected and rebuilt positions and velocities on
every update. Rebuilding does not add a later velocity impulse; on contact-free
updates it preserves the integrated centroid within floating-point roundoff.
The measured late impulse occurs in the contact pass itself.

## What this does and does not reproduce

From the identical native handoff, the 120 Hz body origin rises from 92 cm to
158 cm at about 217 ms, then falls to about 80 cm when the last channel reflects
at 442 ms. It does **not** sit motionless on the floor throughout that interval.
The incoming mean velocity is downward by then; the last contact changes it back
to upward. This explains a staged rebound in the constructed case, but does not
fully reproduce the reported quiet landing followed by a floating kick.

The previously corrected model follower and render-only clearance remain in
place. There is no new collision timer, forced wheel grouping, velocity cap,
bounce multiplier or persistent-probe replacement. Those would not be justified
as an omitted duration conversion by this evidence. The remaining decision is
whether this source contact model's rate-dependent feel warrants an explicitly
designed alternative, informed by playtesting the current presentation fixes.

## Reproduction and checks

```sh
cargo test -p nfm-sim handoff
cargo test -p nfm-sim report_saved_landing_handoffs -- --ignored
```

The report writes `nfm-handoff-summary.csv` and per-state/per-mode traces under
the system temporary directory. Traces stop once all initially pending downward
channels have reflected; their endpoints are not complete-bounce height metrics.
Only the native saved state receives a native-source label. Fractional modern
handoffs are never presented as independent Java evidence.

Active tests verify the native handoff and next update, exact snapshot restoration,
event completion, deterministic replay at 21/60/120/240 Hz, unchanged velocities
through reconstruction and centroid preservation on contact-free updates. They
do not enshrine a particular late-contact duration as desirable gameplay.
