# Late-corner rebound from an identical saved state

The [contact-boundary follow-up](landing-contact-boundary.md) isolates the first
divergence with exact-duration subdivisions: only two half-updates are enough
to miss the native update's remaining-wheel contact, independently of the
gravity integration convention. It introduces no runtime physics change.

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

## Cause qualification: source mismatch, exposed by subdivision

A follow-up separates experimental scaling from inherited source behavior.
From the identical native post-second-update state:

| 120 Hz continuation | Remaining-channel reflection |
| --- | ---: |
| Experimental scaling and Java fixes enabled | 441.67 ms |
| Experimental scaling enabled, Java fixes disabled | 916.67 ms |
| Experimental scaling disabled, Java fixes enabled | 283.33 ms |
| Both disabled | Not within the two-second observation window |

Disabling experimental scaling leaves the original compression turns per fine
update, so that is an ablation, **not a valid proposed 120 Hz configuration**.
These runs establish that neither experimental angular scaling nor Java fixes
alone introduce the delayed contact. They do affect the resulting trajectory;
the table does not independently validate every adaptation.

### Why a rigid rebuild cannot retain all four free movements

The stock four anchors form a parallelogram. For either coordinate, opposite
corners satisfy this identity before and after **any** rigid transform:

```
point0 + point3 - point1 - point2 = 0
```

In the saved partial landing, the same combination of vertical velocity channels
is about 165.60 source units per authored update, rather than zero. Independent
free travel therefore makes the temporary points nonplanar. At the first 120 Hz
update their vertical opposite-corner discrepancy is about 28.64 cm. Rebuilding
returns that discrepancy to zero, while leaving the velocity channels unchanged.
No choice of rigid roll, pitch or translation can retain all four temporary
positions. This is stronger evidence than observing one endpoint mismatch.

In that first update, the remaining corner loses about 15.17 cm between its free
prediction and its rebuilt position; the body centroid remains unchanged by
rebuilding. Subsequent gravity acts on all channels, while their difference
survives. A coarse update can reach the floor before reconstruction discards
this displacement. Fine updates can repeatedly rebuild before it gets there.
This changes which channels reflect together and when the final contact occurs.

An active component test checks the parallelogram identity, its exact violation
from `velocity_discrepancy * elapsed`, centroid preservation and unchanged
channels at 60/120/240 Hz. It does not require a chosen late-contact duration.

### Independent native delayed-contact control

The native runner now also advances the original case for two source updates,
then optionally raises only the body origin by 70 cm. Velocity channels,
orientation and all other dynamics remain unchanged. Both the unraised control
and raised continuation run unmodified `Mad.drive` and `sourceStunts` for 21 more
updates. Their complete observation timelines match the Rust source-step path.

| Original Java continuation | Remaining channel first reflects |
| --- | ---: |
| Unraised control | Update 1: 48.18 ms |
| Origin raised 70 cm | Update 8: 385.45 ms |

In the raised control the origin first rises, then falls, and the still-downward
channel finally reflects. This is a deliberately constructed starting state to
isolate the source mechanism, **not a recorded ordinary Java jump**, and not
proof that the native gameplay commonly produces this state. The two fixtures
are `landing_handoff_control_visual.csv` and
`landing_handoff_raised_visual.csv`; tick zero records the actual handoff.

### Classification and next boundary

The temporary-probe/retained-velocity mismatch is inherited from Java, not a new
persistent geometry change or delayed impulse introduced by the port. Our
extension still exposes it differently at fine timesteps; calling the source
code correctly ported does not make that gameplay difference resolved. This is
not classified as a Java bug merely because its controlled continuation looks
odd, and no new Java-fix branch is added.

The next boundary to qualify is how the source pair controller transfers these
independent corner motions into the retained rigid pose. A proposed adaptation
must explain that coupling, rather than increase restitution, delay all contacts,
undo the coordinate inverse, or assume every corner displacement can be retained
by rotating a rigid rectangle. No new runtime response is introduced here.

Validation for this follow-up: 486 simulation/content unit tests pass, including
both new focused checks. All pinned Java fixtures verify, including both new
handoff timelines. Strict all-target/all-feature Clippy for simulation, content
and tools, formatting and whitespace checks pass. No production physics changes.


The subsequent [display-layer measurement](landing-display-layers.md) includes
actual body deformation, separate tire meshes and the final display transform.
It isolates and fixes a tire-clearance omission while confirming a late virtual
contact can deliver another impulse with the visible car already above ground.
