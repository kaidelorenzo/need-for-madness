# Visual effects baseline

The race has simple modern equivalents of the original Java effects. The goal is
recognizable feedback and coverage, not matching its painter renderer or exact
random animation. Particle shapes are deliberately basic; visual playtesting and
art polish remain separate work.

| Java reference | Current baseline |
| --- | --- |
| [`ContO.dust` / `pdust`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1908) | Wheel-positioned dust on loose surfaces/skids and hard landings; pale tire smoke for paved skids. Dust takes its color from stage ground. Surface classification uses snapshot skid metadata, not exact per-wheel contact events. |
| [`ContO.sprk` / `dsprk`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L2103) | Impact spark bursts, repeated sparks when an overturned moving car scrapes the ground, and wall-scraping sparks from the existing contact observation even without new damage. |
| [`Plane.chip`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Plane.java#L526) | Small tumbling fragments on substantial damage and destruction. Fragments use the car's selected primary paint, falling back to its authored primary color. |
| [`Plane.embos`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Plane.java#L283) | A brief expanding destruction flash, debris and sparks, followed by rising fire and smoke. Authoritative geometry deformation and progressive paint wear provide the damaged body. The original polygon swelling/jitter is represented by this simpler burst, not copied. |
| [`ContO.fixit`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1578) | A brief translucent cyan flash and outward repair pulse; repaired geometry/paint returns from the new race snapshot. |
| [`ContO.electrify`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1764) | Rotating emissive repair rings and changing lightning arcs at the original reference rotation speed. |
| [`Medium.newstars` / `drawstars`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1542) | Forty simple twinkling stars on stages declaring `lightson()`. |
| [`Medium.d` sky brightness](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1734) | An asymmetric sky-brightness pulse on original stage 26, including its stage color snap. Custom stage text can opt in with `lightning()`. This is sky illumination, not a lightning-bolt mesh. |
| Original atmosphere, shadows and race cues | Authored fog, clouds, mountains and ground colors/textures; modern shadows; emissive light polygons; animated finish overlays; impact camera shake; power/reserve HUD, checkpoint guidance, countdown and race-result overlays. These are functional counterparts, not exact copies of Java's HUD transitions. |

`GameSparker` enables the stage-26 sky effect independently of the stage text;
the content loader preserves that mapping. Night/sky-effect flags participate in
content agreement. All multiplayer participants must use a matching build.

## Presentation ownership

`presentation/effects.rs` observes snapshots and schedules effects.
`effects/particles.rs` owns shared meshes/materials and particle integration;
`effects/sky.rs` owns sky pulses and stars. Repair beacon geometry and animation
remain in `presentation/repair.rs`. None modifies the simulation, AI, controls,
rollback snapshots or physics RNG.

One-shot events use a monotonic frame observer to avoid replaying the same impact
on every rendered frame. Predicted events can be lost or survive a correction;
these are disposable cosmetics, not a guaranteed simulation event stream.
Continuous dust, scraping and wreck fire use render time, independent of physics
Hz. Fire/smoke continues over the end screen; driving dust stops when the
race ends. Smoke rises instead of sharing the sparks' falling acceleration.

Tiny particles and stars use shared low-resolution icospheres rather than dense
UV spheres. No custom particle shader or extra rendering pass is needed.
Particles share geometry/materials, expire by elapsed render time, and are capped
at 2048 live entities across the race. Restart removes the previous round's
particles. Tests initialize real Bevy presentation systems without a renderer to
verify event coverage, one-shot suppression, continuous wreck fire, expiration,
budget limits, restart cleanup, sky animation and content flags. These checks do
not replace visual testing of appearance, transparency sorting or performance on
target GPUs.


Car polygon borders render in previews and races. See the [source rules and
material implementation](car-outlines.md) for authored edge masks, DPI sizing,
night/glass treatment and remaining visual qualification work.


## Local damage appearance

Paint wear follows the deformed polygon rather than the car's total health.
The [source palette](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2090)
caps saturation and brightness, then shifts badly damaged paint toward orange
and brown. Original gray faces, glass and light polygons are exempt from this
paint treatment. Glass retains its authored translucent color and its deformed
shape. No additional shader or render pass is needed.

Java accumulates a separate `bfase` impact value on each face. Our presentation
uses the largest displacement from that face's pristine geometry as a local
phase proxy in authored units. This is deliberately approximate, not an exact
port of that counter. It derives entirely from snapshots, so repairs and rollback
restore the corresponding appearance without extra visual history. Mesh uploads
follow actual polygon changes rather than unrelated health increments.

Impact sparks and fragments originate at the displacement-weighted center of
newly changed vertices, with the existing chassis-center fallback for damage
without deformation. Smoke, fire and destruction remain the inexpensive baseline
effects above. Unit tests check source color thresholds, untouched/gray faces,
repair restoration, impact location and the existing effect lifecycle.
